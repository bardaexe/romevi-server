// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Every personal vehicle there is, which of them are out, and what is waiting to be told.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use romevi_session::entity::EntityId;
use serde_json::{Value, json};

use super::Problem;
use super::record::{Condition, Record, Spot};
use crate::world::entities::Refusal;

/// The most vehicles one owner has.
pub(crate) const MAX_OWNED: usize = 100;
/// The most of one owner's vehicles that are out at once.
pub(crate) const MAX_OUT: usize = 10;
/// The most calls that wait for the resources' word.
const MAX_CALLS: usize = 256;

/// The hooks' names.
pub(crate) mod hook {
    pub(crate) const ADDED: &str = "PersonalVehicle.OnAdded";
    pub(crate) const REMOVED: &str = "PersonalVehicle.OnRemoved";
    pub(crate) const CHANGED: &str = "PersonalVehicle.OnChanged";
    pub(crate) const CALLING: &str = "PersonalVehicle.OnCalling";
    pub(crate) const CALLED: &str = "PersonalVehicle.OnCalled";
    pub(crate) const STORED: &str = "PersonalVehicle.OnStored";
    pub(crate) const DESTROYED: &str = "PersonalVehicle.OnDestroyed";
    /// The class's own: a vehicle came into the world, so its icon can follow it.
    pub(crate) const WENT_OUT: &str = "romevi:personalVehicleOut";
}

/// Something a hook is told.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Told {
    pub hook: &'static str,
    pub args: Vec<Value>,
}

/// A call or a delivery that waits for the resources' word.
#[derive(Clone, Debug)]
pub(crate) struct Call {
    pub number: u64,
    pub vehicle: u64,
    /// Who asked: the vehicle comes into the world as this resource's.
    pub resource: String,
    /// Where to; none: beside its owner.
    pub spot: Option<Spot>,
    /// `call` or `deliver`.
    pub how: &'static str,
}

struct Entry {
    record: Record,
    /// Its vehicle in the world.
    out: Option<EntityId>,
    /// Its owner was seen on the server since it was added or taken out.
    owner_seen: bool,
    /// It changed since it was written down.
    unsaved: bool,
}

/// See the module.
#[derive(Default)]
pub(crate) struct Book {
    entries: BTreeMap<u64, Entry>,
    owners: BTreeMap<String, BTreeSet<u64>>,
    /// Those out in the world.
    out: BTreeMap<EntityId, u64>,
    /// Those that go with their owner.
    passing: BTreeSet<u64>,
    last: u64,
    last_call: u64,
    pub(super) told: Vec<Told>,
    pub(super) calls: Vec<Call>,
    /// When the ones that are out were last looked at, and last written down.
    pub(super) looked: Option<Instant>,
    pub(super) saved: Option<Instant>,
}

impl Book {
    pub(super) fn new(kept: Vec<(u64, Record)>, last: u64) -> Self {
        let mut book = Self {
            last,
            ..Self::default()
        };
        for (id, record) in kept {
            book.put(id, record);
        }
        book
    }

    fn put(&mut self, id: u64, record: Record) {
        self.owners
            .entry(record.owner.clone())
            .or_default()
            .insert(id);
        if !record.kept {
            self.passing.insert(id);
        }
        self.entries.insert(
            id,
            Entry {
                record,
                out: None,
                owner_seen: false,
                unsaved: false,
            },
        );
    }

    pub(super) fn add(&mut self, record: Record) -> Result<u64, Problem> {
        self.room(&record.owner)?;
        self.last += 1;
        self.put(self.last, record);
        self.tell(hook::ADDED, vec![json!(self.last)]);
        Ok(self.last)
    }

    fn room(&self, owner: &str) -> Result<(), Problem> {
        let owned = self.owners.get(owner).map_or(0, BTreeSet::len);
        if owned < MAX_OWNED {
            Ok(())
        } else {
            Err(Problem::Full)
        }
    }

    pub(super) fn tell(&mut self, hook: &'static str, args: Vec<Value>) {
        self.told.push(Told { hook, args });
    }

    pub(super) fn record(&self, id: u64) -> Option<&Record> {
        Some(&self.entries.get(&id)?.record)
    }

    pub(super) fn list(&self, owner: Option<&str>) -> Vec<u64> {
        match owner {
            Some(owner) => self
                .owners
                .get(owner)
                .into_iter()
                .flatten()
                .copied()
                .collect(),
            None => self.entries.keys().copied().collect(),
        }
    }

    /// Changes vehicle `id`, and tells of `what` when it is a word.
    pub(super) fn edit(
        &mut self,
        id: u64,
        what: Option<&'static str>,
        edit: impl FnOnce(&mut Record),
    ) -> Result<(), Problem> {
        let entry = self.entries.get_mut(&id).ok_or(Problem::Gone)?;
        let before = entry.record.clone();
        edit(&mut entry.record);
        if entry.record == before {
            return Ok(());
        }
        entry.unsaved = true;
        if let Some(what) = what {
            self.tell(hook::CHANGED, vec![json!(id), json!(what)]);
        }
        Ok(())
    }

    /// Vehicle `id` is `owner`'s from now on.
    pub(super) fn give(&mut self, id: u64, owner: &str, kept: bool) -> Result<(), Problem> {
        let entry = self.entries.get(&id).ok_or(Problem::Gone)?;
        let before = entry.record.owner.clone();
        if before == owner {
            return Ok(());
        }
        self.room(owner)?;
        self.disown(&before, id);
        self.owners.entry(owner.to_owned()).or_default().insert(id);
        if let Some(entry) = self.entries.get_mut(&id) {
            entry.owner_seen = false;
        }
        if kept {
            self.passing.remove(&id);
        } else {
            self.passing.insert(id);
        }
        self.edit(id, Some("owner"), |record| {
            owner.clone_into(&mut record.owner);
            record.kept = kept;
        })
    }

    fn disown(&mut self, owner: &str, id: u64) {
        if let Some(owned) = self.owners.get_mut(owner) {
            owned.remove(&id);
            if owned.is_empty() {
                self.owners.remove(owner);
            }
        }
    }

    /// Forgets vehicle `id`; the hook hears how it was at the end.
    pub(super) fn remove(&mut self, id: u64, why: &str) -> Option<Record> {
        let entry = self.entries.remove(&id)?;
        self.disown(&entry.record.owner, id);
        self.passing.remove(&id);
        if let Some(entity) = entry.out {
            self.out.remove(&entity);
        }
        let last = serde_json::to_value(&entry.record).unwrap_or_default();
        let model = json!(entry.record.model);
        self.tell(hook::REMOVED, vec![json!(id), model, last, json!(why)]);
        Some(entry.record)
    }

    // Out in the world ---------------------------------------------------------------------------

    pub(super) fn entity(&self, id: u64) -> Option<EntityId> {
        self.entries.get(&id)?.out
    }

    pub(super) fn of_entity(&self, entity: EntityId) -> Option<u64> {
        self.out.get(&entity).copied()
    }

    /// Every one that is out, with its vehicle and its owner.
    pub(super) fn all_out(&self) -> Vec<(u64, EntityId, String)> {
        self.out
            .iter()
            .filter_map(|(entity, id)| Some((*id, *entity, self.record(*id)?.owner.clone())))
            .collect()
    }

    /// Whether vehicle `id` may be taken out now.
    pub(super) fn may_go_out(&self, id: u64) -> Result<&Record, Problem> {
        let entry = self.entries.get(&id).ok_or(Problem::Gone)?;
        if entry.out.is_some() {
            return Err(Problem::Out);
        }
        if entry.record.condition.destroyed {
            return Err(Problem::Destroyed);
        }
        let out = self.owners[&entry.record.owner]
            .iter()
            .filter(|id| self.entity(**id).is_some())
            .count();
        if out >= MAX_OUT {
            return Err(Problem::ManyOut);
        }
        Ok(&entry.record)
    }

    pub(super) fn went_out(&mut self, id: u64, entity: EntityId) {
        if let Some(entry) = self.entries.get_mut(&id) {
            entry.out = Some(entity);
            entry.owner_seen = false;
            self.out.insert(entity, id);
            self.tell(hook::WENT_OUT, vec![json!(id)]);
        }
    }

    /// Vehicle `id` is in the world no more.
    pub(super) fn came_in(&mut self, id: u64) {
        if let Some(entity) = self.entries.get_mut(&id).and_then(|entry| entry.out.take()) {
            self.out.remove(&entity);
        }
    }

    /// How vehicle `id` stands in the world.
    pub(super) fn seen(&mut self, id: u64, condition: Condition, spot: Spot) {
        let _ = self.edit(id, None, |record| {
            // What the server does not know yet stays as it was.
            let before = &record.condition;
            record.condition = Condition {
                fuel: condition.fuel.or(before.fuel),
                dirt: condition.dirt.or(before.dirt),
                ..condition
            };
            record.place = Some(spot);
        });
    }

    /// Notes which owners are here (`present`): the vehicles that lost theirs, those out first
    /// and those that go with their owner second.
    pub(super) fn left_behind(&mut self, present: &BTreeSet<String>) -> (Vec<u64>, Vec<u64>) {
        let (mut out, mut passing) = (Vec::new(), Vec::new());
        let watched: BTreeSet<u64> = self.out.values().chain(&self.passing).copied().collect();
        for id in watched {
            let Some(entry) = self.entries.get_mut(&id) else {
                continue;
            };
            if present.contains(&entry.record.owner) {
                entry.owner_seen = true;
            } else if entry.owner_seen && entry.out.is_some() {
                out.push(id);
            } else if entry.owner_seen {
                passing.push(id);
            }
        }
        (out, passing)
    }

    // Kept ---------------------------------------------------------------------------------------

    /// Vehicle `id` to be written down now; none when it is not one that is kept.
    pub(super) fn save_now(&mut self, id: u64) -> Option<Record> {
        let entry = self.entries.get_mut(&id)?;
        entry.unsaved = false;
        entry.record.kept.then(|| entry.record.clone())
    }

    /// Those out in the world that changed since they were written down.
    pub(super) fn unsaved(&self) -> Vec<u64> {
        self.out
            .values()
            .filter(|id| self.entries.get(id).is_some_and(|entry| entry.unsaved))
            .copied()
            .collect()
    }

    // Calls --------------------------------------------------------------------------------------

    /// A call the resources are asked about next: its number.
    pub(super) fn call(&mut self, mut call: Call) -> Result<u64, Problem> {
        if self.calls.len() >= MAX_CALLS {
            return Err(Problem::World(Refusal::Busy));
        }
        self.last_call += 1;
        call.number = self.last_call;
        self.calls.push(call);
        Ok(self.last_call)
    }
}
