// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The looks resources gave shared vehicles (protocol 20, `vehicleLooks`), fitted on this game's
//! copies: from a server that does not tell everything on a vehicle (`super::parts`).
//!
//! - A look is fitted only on a copy that stands still ([`STILL`]) with nobody in it: fitting
//!   parts on a car that moves or has someone in it can shake it or throw them out. Until then it
//!   waits, looked at every [`WAIT_EARLY`] for [`EARLY_FOR`], then every [`WAIT_LATE`].
//! - The version goes first: it brings its own kit, which decides which parts fit.
//! - Each part is vetted against the game's own catalog before it goes on: its slot must be one
//!   the catalog has, and a part in a paint slot must be one of the catalog's paints. A part
//!   already on is left.
//! - A new list replaces the old: the parts this game fitted for the old one and the new one
//!   leaves out are taken off first, in the same wait for the car to stand empty (no look at all
//!   takes off every part this game fitted). Parts the car came with, or that another game's
//!   order did not fit here, are not touched. The version stays: no native undoes one.
//! - The game says nothing when it fits a part: what is on is read back after. A pass that left
//!   parts off is tried again, at most [`MAX_PASSES`] times; then the copy keeps what it has and
//!   the log says how many did not fit, once.
//! - At most [`APPLIES_PER_FRAME`] passes a frame, over every vehicle.
//! - Fitting a part turns the siren off: one that was on is turned on again.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use romevi_session::entity::EntityId;

/// Slower than this, in metres a second, a car stands still.
pub(crate) const STILL: f32 = 0.15;
/// How often a look waiting for its car to stand empty is looked at, at first,
pub(crate) const WAIT_EARLY: Duration = Duration::from_secs(1);
/// ... for this long,
pub(crate) const EARLY_FOR: Duration = Duration::from_secs(180);
/// ... and after that.
pub(crate) const WAIT_LATE: Duration = Duration::from_secs(10);
/// The most passes at one copy's look.
pub(crate) const MAX_PASSES: u32 = 5;
/// The most passes a frame.
pub(crate) const APPLIES_PER_FRAME: usize = 2;
/// The paint slots of the game's vehicle catalog, by their keys: a part in one of them must be
/// a paint the catalog has. Read from the game's vehicle catalog; still to be seen in the game.
pub(crate) const PAINT_SLOTS: [u32; 4] = [0xFDB5_08CB, 0x9685_3611, 0x5A3D_8325, 0x32A8_7BF6];

/// The game's vehicle natives, as the fitting calls them; the tests give a fake.
pub(crate) trait Garage {
    /// The copy's speed, and whether nobody is in it; none when the copy is gone.
    fn still_and_empty(&mut self, car: u128) -> Option<(f32, bool)>;
    fn set_preset(&mut self, car: u128, preset: u32);
    /// The catalog's slot of `part`; none when the catalog does not have it.
    fn slot_of(&mut self, part: u32) -> Option<u32>;
    /// Whether `part` is one of the catalog's paints.
    fn is_paint(&mut self, part: u32) -> bool;
    /// The part in `slot` of the copy; none for none.
    fn in_slot(&mut self, car: u128, slot: u32) -> Option<u32>;
    fn fit(&mut self, car: u128, part: u32);
    /// Take `part` off the copy.
    fn remove(&mut self, car: u128, part: u32);
    fn siren(&mut self, car: u128) -> bool;
    fn set_siren(&mut self, car: u128, on: bool);
}

/// One vehicle's look, and how far it is on this game's copy.
#[derive(Debug)]
struct Fitting {
    preset: u32,
    parts: Vec<u32>,
    /// The copy it is fitted on; a new copy starts over.
    car: Option<u128>,
    /// Parts this game fitted on `car` that are on it, and parts of an older list to take off.
    fitted: BTreeSet<u32>,
    dropped: Vec<u32>,
    preset_done: bool,
    passes: u32,
    done: bool,
    /// When it began to wait for the car to stand empty, and when it is looked at next.
    waiting_since: Option<Instant>,
    next: Option<Instant>,
}

impl Fitting {
    fn new(preset: u32, parts: Vec<u32>) -> Self {
        Self {
            preset,
            parts,
            car: None,
            fitted: BTreeSet::new(),
            dropped: Vec::new(),
            preset_done: false,
            passes: 0,
            done: false,
            waiting_since: None,
            next: None,
        }
    }

    fn start_over(&mut self, car: Option<u128>) {
        *self = Self {
            car,
            ..Self::new(self.preset, std::mem::take(&mut self.parts))
        };
    }
}

/// Every look this game was told, by vehicle.
#[derive(Debug, Default)]
pub(crate) struct Looks {
    looks: BTreeMap<EntityId, Fitting>,
}

impl Looks {
    /// Vehicle `id` looks like this now; preset 0 and no parts: it has no look any more (its
    /// copy keeps its version, and the parts this game fitted come off).
    pub(crate) fn told(&mut self, id: EntityId, preset: u32, parts: Vec<u32>) {
        let same = self
            .looks
            .get(&id)
            .is_some_and(|fitting| fitting.preset == preset && fitting.parts == parts);
        if same {
            return;
        }
        let old = self.looks.remove(&id);
        let mut fitting = Fitting::new(preset, parts);
        // What this game fitted for the old list on the same copy, and the new one leaves out.
        if let Some(old) = old {
            fitting.car = old.car;
            fitting.dropped = old.dropped;
            fitting.dropped.extend(old.fitted.iter().copied());
            fitting.dropped.retain(|part| !fitting.parts.contains(part));
            fitting.dropped.sort_unstable();
            fitting.dropped.dedup();
            fitting.fitted = old.fitted;
            fitting.fitted.retain(|part| fitting.parts.contains(part));
        }
        if fitting.preset != 0 || !fitting.parts.is_empty() || !fitting.dropped.is_empty() {
            self.looks.insert(id, fitting);
        }
    }

    pub(crate) fn clear(&mut self) {
        self.looks.clear();
    }

    /// One frame: at most [`APPLIES_PER_FRAME`] passes at the copies `copy` names.
    pub(crate) fn frame(
        &mut self,
        garage: &mut impl Garage,
        copy: impl Fn(EntityId) -> Option<u128>,
        now: Instant,
    ) {
        let mut passes = 0;
        for (id, fitting) in &mut self.looks {
            if passes >= APPLIES_PER_FRAME {
                break;
            }
            let car = copy(*id);
            if car != fitting.car {
                fitting.start_over(car);
            }
            let Some(car) = car else { continue };
            if fitting.done || fitting.next.is_some_and(|next| now < next) {
                continue;
            }
            match garage.still_and_empty(car) {
                Some((speed, true)) if speed < STILL => {}
                Some(_) => {
                    let since = *fitting.waiting_since.get_or_insert(now);
                    let wait = if now.saturating_duration_since(since) < EARLY_FOR {
                        WAIT_EARLY
                    } else {
                        WAIT_LATE
                    };
                    fitting.next = Some(now + wait);
                    continue;
                }
                None => continue,
            }
            passes += 1;
            fitting.waiting_since = None;
            pass(garage, car, *id, fitting, now);
        }
        // A look taken away whose parts are off is forgotten.
        self.looks.retain(|_, fitting| {
            !(fitting.done && fitting.preset == 0 && fitting.parts.is_empty())
        });
    }
}

/// One pass at `fitting` on `car`, which stands still and empty.
fn pass(garage: &mut impl Garage, car: u128, id: EntityId, fitting: &mut Fitting, now: Instant) {
    let siren = garage.siren(car);
    for part in std::mem::take(&mut fitting.dropped) {
        garage.remove(car, part);
    }
    if !fitting.preset_done && fitting.preset != 0 {
        garage.set_preset(car, fitting.preset);
    }
    fitting.preset_done = true;
    let mut vetted = Vec::new();
    // The parts this pass fitted: those that are on after it are this game's.
    let mut tried = Vec::new();
    for part in &fitting.parts {
        let Some(slot) = garage.slot_of(*part) else {
            continue;
        };
        if PAINT_SLOTS.contains(&slot) && !garage.is_paint(*part) {
            continue;
        }
        if garage.in_slot(car, slot) != Some(*part) {
            garage.fit(car, *part);
            tried.push(*part);
        }
        vetted.push((*part, slot));
    }
    if siren && !garage.siren(car) {
        garage.set_siren(car, true);
    }
    let mut missing = 0;
    for (part, slot) in &vetted {
        if garage.in_slot(car, *slot) != Some(*part) {
            missing += 1;
        } else if tried.contains(part) {
            fitting.fitted.insert(*part);
        }
    }
    fitting.passes += 1;
    if missing == 0 {
        fitting.done = true;
        let left_out = fitting.parts.len() - vetted.len();
        tracing::info!(
            "vehicle look: {} on vehicle {}: {} part(s) on, {left_out} not in the game's catalog",
            fitting.preset,
            id.get(),
            vetted.len()
        );
    } else if fitting.passes >= MAX_PASSES {
        fitting.done = true;
        tracing::info!(
            "vehicle look: {missing} part(s) did not fit vehicle {} after {MAX_PASSES} passes; it keeps what it has",
            id.get()
        );
    } else {
        fitting.next = Some(now + WAIT_EARLY);
    }
}
