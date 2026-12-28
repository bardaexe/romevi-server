// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The broken parts of the shared vehicles (protocol 34): doors off, tyres burst and windows
//! gone, put on this game's copies as the views have them, and read back from the cars this game
//! simulates. The decisions alone, over [`BodyShop`] (the game's natives, `condition_game`; the
//! tests give a fake).
//!
//! Per copy, the car this game simulates too:
//!
//! - **First sight:** the views' parts are broken.
//! - **Another repair count:** the whole copy is repaired (the game puts no single door or window
//!   back), then the views' parts are broken.
//! - **More parts in the views:** those are broken.
//! - **Keeping** (every [`KEEP_EVERY`]): parts the copy shows whole again, because the game or a
//!   script repaired it, are broken again. A part it does not take after [`KEEPS_TRIED`] looks is
//!   logged and left. At a gas station whose Repair the player may have bought, a copy shown
//!   whole, or whose health jumped to full, is said repaired (`vehicle.repaired`) and left whole
//!   for the server's answer first (`super::condition_service`).
//! - **Reading** (the cars this game simulates, not within [`SETTLE`] of a change made here): a
//!   part broken here that the views lack is said (`vehicle.condition`), under the views' repair
//!   count, so the server lets go of one that crossed a repair.
//!
//! A car whose model's bones are not loaded yet is left alone (read, broken and kept) until they
//! are.
//!
//! Only parts are touched: a copy is never placed, turned or given a speed here, so a change
//! never sets a moving car back.
//!
//! A part a model does not have may read as broken (its windows do). Which those are is learnt by
//! model: its windows from a copy whose windows the game says are all unbroken, and every part
//! from a car this game just repaired, where what still reads broken is not there to break. A
//! part that reads whole once is there after all, and is said again. Until a model is learnt its
//! windows are not said.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::condition::{DOORS, VehicleCondition, WHEELS, WINDOWS};
use romevi_session::entity::EntityId;
use romevi_session::packet::ToServer;

use super::condition_service::{Answer, Service};

/// How often the car the local player sits in is read.
pub(super) const READ_DRIVEN_EVERY: Duration = Duration::from_millis(500);
/// How often every other car this game simulates is read.
pub(super) const READ_OTHERS_EVERY: Duration = Duration::from_secs(2);
/// The most cars read in one frame, in turn: a street of parked cars is read over several.
pub(super) const READS_A_FRAME: usize = 4;
/// How often a copy is checked to still show the views' parts.
pub(super) const KEEP_EVERY: Duration = Duration::from_secs(5);
/// The copies' first checks are spread over this many moments of a [`KEEP_EVERY`].
const KEEP_SPREAD: u32 = 8;
/// How many checks in a row a part may stay whole before it is left.
pub(super) const KEEPS_TRIED: u8 = 5;
/// After this game broke or repaired a copy it is not read for this long.
pub(super) const SETTLE: Duration = Duration::from_secs(1);
/// A reading said and not yet in the views is said again after this.
pub(super) const REPORT_AGAIN: Duration = Duration::from_secs(2);

/// The game's vehicle natives this module calls; the tests give a fake. An answer is none when
/// the game does not say.
pub(super) trait BodyShop {
    fn door_off(&mut self, car: u128, door: u8) -> Option<bool>;
    fn any_tyre_burst(&mut self, car: u128) -> Option<bool>;
    fn tyre_burst(&mut self, car: u128, wheel: u8) -> Option<bool>;
    fn every_window_whole(&mut self, car: u128) -> Option<bool>;
    /// False also for a window the model does not have.
    fn window_intact(&mut self, car: u128, window: u8) -> Option<bool>;
    /// Break these parts of the copy; `protected`: it is invincible, and is again afterwards.
    fn break_parts(&mut self, car: u128, parts: &VehicleCondition, protected: bool);
    /// The whole copy repaired, where it is.
    fn repair(&mut self, car: u128);
    /// Its engine and body health.
    fn health(&mut self, car: u128) -> Option<(f32, f32)>;
}

/// One shared vehicle's copy as this step sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Car {
    pub(super) id: EntityId,
    /// The game entity of the copy.
    pub(super) guid: u128,
    pub(super) model: u64,
    /// What the views carry of it.
    pub(super) view: VehicleCondition,
    /// This game simulates it.
    pub(super) simulating: bool,
    /// It takes no damage here: this game does not simulate it, or a resource made it invincible.
    pub(super) protected: bool,
    /// The local player sits in it.
    pub(super) driven: bool,
    /// A wreck, whose parts nobody looks at.
    pub(super) wrecked: bool,
    /// Its model's bones are not known to be missing: its parts may be read and broken.
    pub(super) bones: bool,
    /// The doors the copy has, as door bits (`super::doors_there`): no other door is broken,
    /// read or said. None while the game has no list of them: they are broken once it has.
    pub(super) doors: u32,
    /// The game's own Repair at a gas station may have been bought for it now
    /// (`super::condition_service::serviced`).
    pub(super) serviced: bool,
}

/// What this game did with one copy.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Kept {
    /// The copy it was done to; another starts over.
    guid: u128,
    /// The parts the copy has broken, as this game last broke or read them, and the repair count
    /// they are under; none before first sight.
    applied: Option<VehicleCondition>,
    /// When this game last broke or repaired it.
    changed_at: Option<Instant>,
    read_at: Option<Instant>,
    /// When it is next checked to show the views' parts.
    keep_at: Option<Instant>,
    /// Checks in a row that found a part whole, and the parts it does not take.
    misses: u8,
    refused: VehicleCondition,
    /// What this game last said, and when.
    reported: Option<(VehicleCondition, Instant)>,
    /// This game repaired it, and has not read it since.
    repaired: bool,
    /// Its repair at a gas station, as this game saw it.
    service: Service,
}

/// What this game did with every copy, and the parts each model lacks.
#[derive(Debug, Default)]
pub(super) struct Conditions {
    cars: BTreeMap<EntityId, Kept>,
    /// By model key, the parts it does not have; no entry: not learnt.
    lacking: BTreeMap<u64, VehicleCondition>,
    /// The car read last: the next frame goes on after it.
    read_last: Option<EntityId>,
}

/// Whether `every` passed since `last`.
fn passed(last: Option<Instant>, every: Duration, now: Instant) -> bool {
    last.is_none_or(|at| now.saturating_duration_since(at) >= every)
}

/// The bits below `count` for which `is` answers yes.
fn bits(count: u8, mut is: impl FnMut(u8) -> bool) -> u32 {
    (0..count).fold(0, |mask, n| mask | u32::from(is(n)) << n)
}

impl Conditions {
    /// Another server: what was done with this one's cars is forgotten. What each model lacks is
    /// the game's, whatever server showed it, and stays.
    pub(super) fn leave(&mut self) {
        self.cars.clear();
        self.read_last = None;
    }

    /// Whether anything of a server's cars is still kept.
    pub(super) fn holds(&self) -> bool {
        !self.cars.is_empty()
    }

    /// Every copy's parts put as the views have them, and the simulated cars read. Copies not
    /// among `cars` are forgotten. What to tell the server, if anything.
    pub(super) fn step(
        &mut self,
        shop: &mut impl BodyShop,
        cars: &[Car],
        now: Instant,
    ) -> Vec<ToServer> {
        self.cars
            .retain(|id, _| cars.iter().any(|car| car.id == *id));
        let mut told = Vec::new();
        for car in cars.iter().filter(|car| !car.wrecked && car.bones) {
            let kept = self.cars.entry(car.id).or_default();
            if kept.guid != car.guid {
                *kept = Kept {
                    guid: car.guid,
                    ..Kept::default()
                };
            }
            if kept.applied.is_none() {
                learn(&mut self.lacking, shop, car);
            }
            put(shop, car, kept, now);
            if keep_due(car, kept, now) {
                learn(&mut self.lacking, shop, car);
                let lacking = self.lacking.get(&car.model).copied().unwrap_or_default();
                told.extend(keep(shop, car, kept, &lacking, now));
            }
        }
        told.extend(self.read_some(shop, cars, now));
        told
    }

    /// Read the simulated cars that are due, [`READS_A_FRAME`] at most, going on after the one
    /// read last. What to say.
    fn read_some(&mut self, shop: &mut impl BodyShop, cars: &[Car], now: Instant) -> Vec<ToServer> {
        let mut due: Vec<&Car> = cars
            .iter()
            .filter(|car| car.simulating && !car.wrecked && car.bones)
            .filter(|car| {
                let every = if car.driven {
                    READ_DRIVEN_EVERY
                } else {
                    READ_OTHERS_EVERY
                };
                self.cars.get(&car.id).is_some_and(|kept| {
                    passed(kept.changed_at, SETTLE, now) && passed(kept.read_at, every, now)
                })
            })
            .collect();
        let last = self.read_last;
        due.sort_by_key(|car| (last.is_some_and(|last| car.id <= last), car.id));
        due.truncate(READS_A_FRAME);
        let mut told = Vec::new();
        for car in due {
            self.read_last = Some(car.id);
            learn(&mut self.lacking, shop, car);
            let Some(kept) = self.cars.get_mut(&car.id) else {
                continue;
            };
            kept.read_at = Some(now);
            let raw = reading(shop, car);
            let repaired = std::mem::take(&mut kept.repaired);
            let read = there(&mut self.lacking, car, raw, repaired);
            told.extend(say(car, kept, read, now));
        }
        told
    }
}

/// Learn which windows `car`'s model lacks, when that is not known and all it has are whole.
fn learn(lacking: &mut BTreeMap<u64, VehicleCondition>, shop: &mut impl BodyShop, car: &Car) {
    if lacking.contains_key(&car.model) || shop.every_window_whole(car.guid) != Some(true) {
        return;
    }
    let mut missing = 0;
    for window in 0..WINDOWS {
        match shop.window_intact(car.guid, window) {
            Some(true) => {}
            Some(false) => missing |= 1 << window,
            None => return,
        }
    }
    let missing = VehicleCondition {
        windows_gone: missing,
        ..VehicleCondition::default()
    };
    lacking.insert(car.model, missing);
}

/// What of `raw`, as `car` reads, is broken on a part its model has. A car this game just
/// `repaired` teaches what the model lacks: what reads broken that the views do not have. A part
/// that reads whole is one the model has.
fn there(
    lacking: &mut BTreeMap<u64, VehicleCondition>,
    car: &Car,
    raw: VehicleCondition,
    repaired: bool,
) -> VehicleCondition {
    if repaired {
        let known = lacking.entry(car.model).or_default();
        *known = known.with(&raw.broke(&car.view));
    }
    let Some(known) = lacking.get_mut(&car.model) else {
        return VehicleCondition {
            windows_gone: 0,
            ..raw
        };
    };
    known.doors_off &= raw.doors_off;
    known.tyres_burst &= raw.tyres_burst;
    // No window is read while the game says all are whole: nothing is learnt of them then.
    if raw.windows_gone != 0 {
        known.windows_gone &= raw.windows_gone;
    }
    raw.broke(known)
}

/// Put the views' condition on the copy: first sight, a repair, or more parts.
fn put(shop: &mut impl BodyShop, car: &Car, kept: &mut Kept, now: Instant) {
    let view = car.view;
    // Another game may have broken it since: only a car simulated throughout teaches.
    kept.repaired &= car.simulating;
    let (repair, broken) = match kept.applied {
        None => (false, view),
        Some(applied) if applied.repairs != view.repairs => (true, view),
        Some(applied) => (false, view.broke(&applied)),
    };
    if repair {
        shop.repair(car.guid);
        (kept.misses, kept.refused) = (0, VehicleCondition::default());
        // The server's answer, or a repair of its own: a station's repair is over.
        kept.service = Service::default();
        kept.repaired = car.simulating;
    }
    let on_the_copy = |parts: VehicleCondition| VehicleCondition {
        doors_off: parts.doors_off & car.doors,
        ..parts
    };
    // A door the copy does not have (yet) is not put down as done.
    let (view, broken) = (on_the_copy(view), on_the_copy(broken));
    if !broken.whole() {
        shop.break_parts(car.guid, &broken, car.protected);
    }
    if repair || !broken.whole() {
        kept.changed_at = Some(now);
    }
    kept.applied = Some(match kept.applied {
        Some(applied) if !repair => view.with(&applied),
        _ => view,
    });
}

/// Whether the copy is to be checked now; the next check is set.
fn keep_due(car: &Car, kept: &mut Kept, now: Instant) -> bool {
    let Some(at) = kept.keep_at else {
        let spread = KEEP_EVERY / KEEP_SPREAD * (car.id.get() % KEEP_SPREAD);
        kept.keep_at = Some(now + KEEP_EVERY + spread);
        return false;
    };
    if now < at || !passed(kept.changed_at, SETTLE, now) {
        return false;
    }
    kept.keep_at = Some(now + KEEP_EVERY);
    true
}

/// The views' parts the copy shows whole, but for those it does not take.
fn mended(
    shop: &mut impl BodyShop,
    car: &Car,
    refused: &VehicleCondition,
    lacking: &VehicleCondition,
) -> VehicleCondition {
    let view = car.view.broke(refused).broke(lacking);
    let doors = bits(DOORS, |door| {
        view.doors_off & car.doors & (1 << door) != 0
            && shop.door_off(car.guid, door) == Some(false)
    });
    let tyres = view.tyres_burst != 0 && shop.any_tyre_burst(car.guid) == Some(false);
    let whole = view.windows_gone != 0 && shop.every_window_whole(car.guid) == Some(true);
    VehicleCondition {
        doors_off: doors,
        tyres_burst: if tyres { view.tyres_burst } else { 0 },
        windows_gone: if whole { view.windows_gone } else { 0 },
        repairs: view.repairs,
    }
}

/// Break again what the copy shows whole; a part it does not take is left after
/// [`KEEPS_TRIED`] checks. At a gas station it is first said repaired, and left whole for the
/// server's answer: what to say.
fn keep(
    shop: &mut impl BodyShop,
    car: &Car,
    kept: &mut Kept,
    lacking: &VehicleCondition,
    now: Instant,
) -> Option<ToServer> {
    let mended = mended(shop, car, &kept.refused, lacking);
    let health = if car.serviced {
        shop.health(car.guid)
    } else {
        None
    };
    match kept
        .service
        .answer(car.serviced, (!mended.whole(), health), now)
    {
        Answer::Say => {
            return Some(ToServer::Repaired {
                entity: car.id.get(),
            });
        }
        Answer::Wait => return None,
        Answer::Usual => {}
    }
    if mended.whole() {
        kept.misses = 0;
        return None;
    }
    if kept.misses >= KEEPS_TRIED {
        tracing::info!(
            "vehicle condition: a copy does not take doors {:#b}, tyres {:#b}, windows {:#b}",
            mended.doors_off,
            mended.tyres_burst,
            mended.windows_gone
        );
        kept.refused = kept.refused.with(&mended);
        kept.misses = 0;
        return None;
    }
    kept.misses += 1;
    shop.break_parts(car.guid, &mended, car.protected);
    kept.changed_at = Some(now);
    None
}

/// The parts that read broken in this game, those the model lacks among them.
fn reading(shop: &mut impl BodyShop, car: &Car) -> VehicleCondition {
    let doors = bits(DOORS, |door| {
        car.doors & (1 << door) != 0 && shop.door_off(car.guid, door) == Some(true)
    });
    let mut tyres = 0;
    if shop.any_tyre_burst(car.guid) == Some(true) {
        tyres = bits(WHEELS, |wheel| {
            shop.tyre_burst(car.guid, wheel) == Some(true)
        });
    }
    let mut windows = 0;
    if shop.every_window_whole(car.guid) == Some(false) {
        windows = bits(WINDOWS, |window| {
            shop.window_intact(car.guid, window) == Some(false)
        });
    }
    VehicleCondition {
        doors_off: doors,
        tyres_burst: tyres as u8,
        windows_gone: windows as u16,
        repairs: car.view.repairs,
    }
}

/// `reading` is what the copy has: said when it has a part the views lack, the same not again
/// within [`REPORT_AGAIN`].
fn say(car: &Car, kept: &mut Kept, reading: VehicleCondition, now: Instant) -> Option<ToServer> {
    // Broken here already: not broken again when the views bring it back.
    kept.applied = kept.applied.map(|applied| applied.with(&reading));
    let said = kept
        .reported
        .is_some_and(|(said, at)| said == reading && !passed(Some(at), REPORT_AGAIN, now));
    if said || reading.broke(&car.view).whole() {
        return None;
    }
    kept.reported = Some((reading, now));
    Some(ToServer::Condition {
        entity: car.id.get(),
        doors: reading.doors_off,
        tyres: reading.tyres_burst,
        windows: reading.windows_gone,
        repairs: reading.repairs,
    })
}
