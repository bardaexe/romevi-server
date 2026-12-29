// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Everything fitted on the shared vehicles' copies, the same in every game (`vehicleParts`): the
//! decisions alone, over [`Bench`]. For a server that has it; with an older one, or on a build whose
//! layout this framework does not read, `super::looks` fits what resources gave as before.
//!
//! - **The simulating game says what is on its car** (`vehicle.parts`), once the car is settled
//!   ([`SETTLED`]) and whenever that changed there: in one of the game's own shops, or by a script of
//!   the game. It says the whole list, and says it again until the server's order has it.
//! - **Every other game fits that list**: a slot with another part gets the list's, and a slot the list
//!   leaves empty is emptied. A car of the streets is made with a look of its own in each game; so it
//!   gets the simulating game's.
//! - **What a resource changed since** (`on`, `off`) goes over it in every game, the simulating one too,
//!   which then reads the list again.
//! - A hand-over changes nothing: the game that takes the car over has the server's list on its copy,
//!   and says a list only when something changes from there. What the game that gave it up changed and
//!   did not get told goes back to the server's.
//! - **When.** Paint and what else has no shape ([`SHAPELESS`]) goes on at once, also on a car that
//!   drives. Any other part waits for the car to stand ([`STILL`]), or goes on while the copy is just
//!   made ([`FRESH`]); another version of the model waits for it to stand empty. The game fits parts
//!   over some frames, so the next pass comes when none waits any more.
//! - A bundle (a part that stands for others) never reads as fitted: what a resource gave is tried
//!   [`TRIES`] times and then left.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use romevi_session::entity::EntityId;
use romevi_session::packet::ToServer;
use romevi_session::vehicle_parts::{FittedReading, LIVERY_LAYERS, PartList, VehicleFitting};

use super::looks::STILL;

/// How long a car's parts stay as they are before its game says them.
pub(super) const SETTLED: Duration = Duration::from_secs(2);
/// How often a car is looked at while it is fitted, and otherwise.
pub(super) const BUSY: Duration = Duration::from_millis(250);
pub(super) const IDLE: Duration = Duration::from_secs(1);
/// A list the server did not take up is said again after this.
pub(super) const SAY_AGAIN: Duration = Duration::from_secs(10);
/// A copy this new is not seen yet, or only now: everything goes on at once.
pub(super) const FRESH: Duration = Duration::from_secs(3);
/// The most passes at the server's list on one copy, and at what resources changed since.
pub(super) const PASSES: u32 = 5;
pub(super) const TRIES: u32 = 2;
/// The most vehicles whose whole list is read in one frame.
pub(super) const READS_PER_FRAME: usize = 2;
/// What was told of a vehicle this game does not show is kept this long: the order may come before the
/// view that brings the vehicle.
pub(super) const KEPT: Duration = Duration::from_secs(30);

/// The slots of the liveries, by layer.
const LIVERIES: [u32; LIVERY_LAYERS] = [0x805D_8F10, 0x4626_8FEE];

/// The slots whose parts have no shape: paint, finish and pearl of the five channels, the wheels' and the
/// interior's colours, tints, lights, liveries and the plate. By their keys in the game's catalog.
const SHAPELESS: [u32; 45] = [
    // Body: colour, pearl and finish of each channel.
    0xFDB5_08CB,
    0xACE6_8306,
    0xC22B_0BD3,
    0x9685_3611,
    0x7F52_0968,
    0x1FD5_96CB,
    0x5A3D_8325,
    0x0527_1C29,
    0xDD9E_4400,
    0xCA44_30C4,
    0x69D2_023B,
    0xFD54_46D9,
    0xE2A9_482F,
    0x68DB_E4F2,
    0x6791_DBB5,
    // Wheels: colours, pearl and finish.
    0x8AC0_8784,
    0x5DEA_4CAC,
    0x8384_41F1,
    0x4FDC_EC19,
    0xDD63_A61F,
    0x37F7_6518,
    0xB4E0_AA5F,
    0x815F_9AAD,
    0xDB0D_6047,
    // Interior, its stitching, and the roof's cloth.
    0xA00E_9BB6,
    0x32A8_7BF6,
    0x7EB7_8BC5,
    0x3FF7_D4B1,
    0xCEC3_14C1,
    0x52A6_543A,
    0x1E07_A7C7,
    0xAB14_FFE1,
    0x25A8_7527,
    0x1966_440B,
    // Window tints.
    0xA008_B82C,
    0x8ECA_95B0,
    0xA6C3_459D,
    // Lights: tints in front and behind, headlights, neon.
    0x1EAD_7C99,
    0x9578_6AEB,
    0xDBA0_1671,
    0xD0A6_F538,
    0x15CE_B2AA,
    0x52B4_92A1,
    // Liveries.
    0x805D_8F10,
    0x4626_8FEE,
];

/// Whether the car stands, and whether nobody is in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Standing {
    pub(super) still: bool,
    pub(super) empty: bool,
}

/// The game's vehicle parts, as the fitting reads and changes them; the tests give a fake.
pub(super) trait Bench {
    /// What tells one state of a copy's parts from another.
    type Mark: Clone + PartialEq + std::fmt::Debug;
    /// The copy's present state, and whether parts still wait to be fitted; none when it has none yet.
    fn mark(&mut self, car: u128) -> Option<(Self::Mark, bool)>;
    /// The parts on the copy by slot, in that state.
    fn parts(&mut self, mark: &Self::Mark) -> Option<BTreeMap<u32, u32>>;
    /// The slot the game's catalog has `part` in; none for a part it does not have.
    fn slot_of(&mut self, part: u32) -> Option<u32>;
    /// The copy's speed in metres a second, and whether nobody is in it.
    fn speed_and_empty(&mut self, car: u128) -> Option<(f32, bool)>;
    fn set_preset(&mut self, car: u128, preset: u32);
    fn fit(&mut self, car: u128, part: u32);
    fn remove(&mut self, car: u128, part: u32);
    fn siren(&mut self, car: u128) -> bool;
    fn set_siren(&mut self, car: u128, on: bool);
}

/// A shared vehicle's copy, as this step sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Car {
    pub(super) id: EntityId,
    pub(super) guid: u128,
    pub(super) simulating: bool,
}

/// What is still to be done on a copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Work {
    /// The server's list, this many passes in.
    List(u32),
    /// What resources changed since, this many passes in.
    Change(u32),
    Done,
}

/// This game's copy of one vehicle.
#[derive(Debug)]
struct Copy<M> {
    guid: u128,
    made: Instant,
    preset: u32,
    work: Work,
    /// The server's list last dealt with here.
    list: Vec<u32>,
    /// What the copy had when the work on it was done.
    was: Option<Vec<u32>>,
    /// The state seen last, and since when.
    mark: Option<(M, Instant)>,
    /// What this game said last, and when.
    said: Option<(FittedReading, Instant)>,
    simulating: bool,
    next: Instant,
}

/// One vehicle.
#[derive(Debug)]
struct Vehicle<M> {
    told: Option<VehicleFitting>,
    copy: Option<Copy<M>>,
    /// When it was told of or shown last.
    seen: Instant,
}

/// Every shared vehicle's parts, as this game knows them.
#[derive(Debug)]
pub(super) struct Parts<M> {
    vehicles: BTreeMap<EntityId, Vehicle<M>>,
}

impl<M> Default for Parts<M> {
    fn default() -> Self {
        Self {
            vehicles: BTreeMap::new(),
        }
    }
}

impl<M> Copy<M> {
    fn new(car: &Car, now: Instant) -> Self {
        Self {
            guid: car.guid,
            made: now,
            preset: 0,
            work: Work::Done,
            list: Vec::new(),
            was: None,
            mark: None,
            said: None,
            simulating: car.simulating,
            next: now,
        }
    }

    /// The server told this of the vehicle: what that leaves to do here.
    fn take_up(&mut self, told: &VehicleFitting, now: Instant) {
        let changed = !told.on.is_empty() || !told.off.is_empty();
        let mine = self.said.as_ref().is_some_and(|(said, _)| {
            said.revision == told.revision && said.parts == told.fitted && !changed
        });
        if mine {
            self.was = Some(told.fitted.0.clone());
            self.list.clone_from(&told.fitted.0);
        }
        self.next = now;
        self.work = if !told.fitted.is_empty() && told.fitted.0 != self.list {
            Work::List(0)
        } else if changed || told.preset != self.preset {
            Work::Change(0)
        } else {
            Work::Done
        };
    }
}

impl<M: Clone + PartialEq> Parts<M> {
    /// From the server's order.
    pub(super) fn told(&mut self, id: EntityId, told: VehicleFitting, now: Instant) {
        let vehicle = self.vehicles.entry(id).or_insert(Vehicle {
            told: None,
            copy: None,
            seen: now,
        });
        vehicle.seen = now;
        if vehicle.told.as_ref() == Some(&told) {
            return;
        }
        if let Some(copy) = &mut vehicle.copy {
            copy.take_up(&told, now);
        }
        vehicle.told = Some(told);
    }

    pub(super) fn clear(&mut self) {
        self.vehicles.clear();
    }

    /// One frame over the copies in `cars`: what to tell the server.
    pub(super) fn step(
        &mut self,
        bench: &mut impl Bench<Mark = M>,
        cars: &[Car],
        now: Instant,
    ) -> Vec<ToServer> {
        let mut told = Vec::new();
        let mut reads = 0;
        for car in cars {
            let vehicle = self.vehicles.entry(car.id).or_insert(Vehicle {
                told: None,
                copy: None,
                seen: now,
            });
            vehicle.seen = now;
            let copy = vehicle.at(car, now);
            if now < copy.next || reads >= READS_PER_FRAME {
                continue;
            }
            if car.simulating || copy.work != Work::Done {
                reads += 1;
                told.extend(vehicle.look_at(bench, car, now));
            }
        }
        self.vehicles
            .retain(|_, vehicle| now.saturating_duration_since(vehicle.seen) < KEPT);
        told
    }
}

impl<M: Clone + PartialEq> Vehicle<M> {
    /// The copy `car` is, started over when it is another than before.
    fn at(&mut self, car: &Car, now: Instant) -> &mut Copy<M> {
        if self.copy.as_ref().is_some_and(|copy| copy.guid != car.guid) {
            self.copy = None;
        }
        let told = self.told.as_ref();
        let copy = self.copy.get_or_insert_with(|| {
            let mut copy = Copy::new(car, now);
            if let Some(told) = told {
                copy.take_up(told, now);
            }
            copy
        });
        if copy.simulating && !car.simulating {
            // Handed over: what changed here and was not told goes back to what the server has.
            copy.list.clear();
            if let Some(told) = told {
                copy.take_up(told, now);
            }
        }
        copy.simulating = car.simulating;
        copy
    }

    /// One look at the copy, which is due: something fitted, or its parts said.
    fn look_at(
        &mut self,
        bench: &mut impl Bench<Mark = M>,
        car: &Car,
        now: Instant,
    ) -> Option<ToServer> {
        let copy = self.copy.as_mut()?;
        copy.next = now + IDLE;
        let (mark, waiting) = bench.mark(car.guid)?;
        let same = copy.mark.as_ref().filter(|(before, _)| *before == mark);
        let since = same.map_or(now, |(_, since)| *since);
        copy.mark = Some((mark.clone(), since));
        if waiting {
            copy.next = now + BUSY;
            return None;
        }
        if copy.work != Work::Done {
            let told = self.told.as_ref()?;
            copy.next = now + BUSY;
            let on_it = bench.parts(&mark)?;
            work(bench, copy, told, &on_it, now);
            return None;
        }
        if now.saturating_duration_since(since) < SETTLED {
            copy.next = now + BUSY;
            return None;
        }
        let on_it = bench.parts(&mark)?;
        say(copy, self.told.as_ref(), car, &on_it, now)
    }
}

/// What the settled copy of a car this game simulates has, when the server is to hear of it: it has no
/// list, or resources changed something since, or something changed here.
fn say<M>(
    copy: &mut Copy<M>,
    told: Option<&VehicleFitting>,
    car: &Car,
    on_it: &BTreeMap<u32, u32>,
    now: Instant,
) -> Option<ToServer> {
    let mut parts: Vec<u32> = on_it.values().copied().collect();
    parts.sort_unstable();
    let wanted = told
        .is_none_or(|told| told.fitted.is_empty() || !told.on.is_empty() || !told.off.is_empty());
    let before = copy.was.get_or_insert_with(|| parts.clone());
    if !wanted && *before == parts {
        return None;
    }
    let reading = FittedReading {
        entity: car.id.get(),
        revision: told.map_or(0, |told| told.revision),
        parts: PartList(parts),
        liveries: LIVERIES.map(|slot| on_it.get(&slot).copied().unwrap_or_default()),
    };
    let said = copy.said.as_ref().is_some_and(|(said, at)| {
        *said == reading && now.saturating_duration_since(*at) < SAY_AGAIN
    });
    if said {
        return None;
    }
    copy.said = Some((reading.clone(), now));
    Some(ToServer::Fitted(reading))
}

/// What one pass puts on and takes off, in this order.
#[derive(Debug, Default)]
struct Pass {
    /// Each part to take off, and its slot.
    off: Vec<(u32, u32)>,
    on: Vec<(u32, u32)>,
}

/// What `told`'s list wants changed on a copy with `on_it`: another part in a slot, and nothing in a
/// slot the list leaves empty. A part the catalog does not have is let go.
fn by_the_list(bench: &mut impl Bench, told: &VehicleFitting, on_it: &BTreeMap<u32, u32>) -> Pass {
    let mut wanted = BTreeMap::new();
    for part in &told.fitted.0 {
        if let Some(slot) = bench.slot_of(*part) {
            wanted.insert(slot, *part);
        }
    }
    let missing = |slot: &u32| !wanted.contains_key(slot);
    let differs = |(slot, part): &(&u32, &u32)| on_it.get(slot) != Some(part);
    Pass {
        off: on_it
            .iter()
            .filter(|(slot, _)| missing(slot))
            .map(|(slot, part)| (*slot, *part))
            .collect(),
        on: wanted
            .iter()
            .filter(differs)
            .map(|(slot, part)| (*slot, *part))
            .collect(),
    }
}

/// What resources changed since the list and a copy with `on_it` does not show. Of two parts for one
/// slot the later counts.
fn by_the_change(
    bench: &mut impl Bench,
    told: &VehicleFitting,
    on_it: &BTreeMap<u32, u32>,
) -> Pass {
    let mut pass = Pass::default();
    let mut taken = BTreeSet::new();
    for part in told.on.iter().rev() {
        if let Some(slot) = bench.slot_of(*part)
            && taken.insert(slot)
            && on_it.get(&slot) != Some(part)
        {
            pass.on.push((slot, *part));
        }
    }
    pass.on.reverse();
    pass.off = on_it
        .iter()
        .filter(|(_, part)| told.off.contains(part))
        .map(|(slot, part)| (*slot, *part))
        .collect();
    pass
}

/// One pass at `copy`, on which nothing waits: what may go on now does. The copy goes to its next work
/// when nothing is left, or after as many passes as that work gets.
fn work<B: Bench>(
    bench: &mut B,
    copy: &mut Copy<B::Mark>,
    told: &VehicleFitting,
    on_it: &BTreeMap<u32, u32>,
    now: Instant,
) {
    let Some((speed, empty)) = bench.speed_and_empty(copy.guid) else {
        return;
    };
    let fresh = now.saturating_duration_since(copy.made) < FRESH;
    let standing = Standing {
        still: speed < STILL,
        empty,
    };
    if told.preset != 0 && told.preset != copy.preset {
        if fresh || (standing.still && standing.empty) {
            copy.preset = told.preset;
            keeping_the_siren(bench, copy.guid, |bench| {
                bench.set_preset(copy.guid, told.preset);
            });
        } else {
            copy.next = now + IDLE;
        }
        return;
    }
    let (mut pass, passes, most) = match copy.work {
        Work::List(passes) => (by_the_list(bench, told, on_it), passes, PASSES),
        Work::Change(passes) => (by_the_change(bench, told, on_it), passes, TRIES),
        Work::Done => return,
    };
    if (pass.on.is_empty() && pass.off.is_empty()) || passes >= most {
        finish(copy, told, &pass, now);
        return;
    }
    let now_or_later = |(slot, _): &(u32, u32)| fresh || standing.still || SHAPELESS.contains(slot);
    pass.off.retain(now_or_later);
    pass.on.retain(now_or_later);
    if pass.on.is_empty() && pass.off.is_empty() {
        // The rest waits for the car to stand.
        copy.next = now + IDLE;
        return;
    }
    let guid = copy.guid;
    keeping_the_siren(bench, guid, |bench| {
        pass.off
            .iter()
            .for_each(|(_, part)| bench.remove(guid, *part));
        pass.on.iter().for_each(|(_, part)| bench.fit(guid, *part));
    });
    copy.work = match copy.work {
        Work::List(passes) => Work::List(passes + 1),
        Work::Change(passes) => Work::Change(passes + 1),
        Work::Done => Work::Done,
    };
}

/// The present work on `copy` is over, with `left` not done.
fn finish<M>(copy: &mut Copy<M>, told: &VehicleFitting, left: &Pass, now: Instant) {
    let id = told.entity;
    if !left.on.is_empty() || !left.off.is_empty() {
        tracing::debug!(
            "vehicle parts: {} part(s) did not go on vehicle {id} and {} not off; it keeps what it has",
            left.on.len(),
            left.off.len()
        );
    }
    copy.work = match copy.work {
        Work::List(_) if !told.on.is_empty() || !told.off.is_empty() => Work::Change(0),
        _ => Work::Done,
    };
    copy.list.clone_from(&told.fitted.0);
    copy.next = now;
    // What it has once it settled is where a change is told from.
    copy.was = None;
}

/// Fitting a part turns the siren off: one that was on is turned on again.
fn keeping_the_siren<B: Bench>(bench: &mut B, car: u128, fit: impl FnOnce(&mut B)) {
    let siren = bench.siren(car);
    fit(bench);
    if siren && !bench.siren(car) {
        bench.set_siren(car, true);
    }
}
