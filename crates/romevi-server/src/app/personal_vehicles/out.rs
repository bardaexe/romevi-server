// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Personal vehicles out in the world: taken out, brought to a place, looked after and put away.
//! In the world each is an ordinary shared vehicle; here is only what makes it this one.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use romevi_session::condition::VehicleCondition;
use romevi_session::entity::{Body, DIRT_STEPS, EntityId, FUEL_STEPS, Kind, Take, take};
use romevi_session::plate::Plate;
use serde_json::json;

use super::book::{Call, hook};
use super::record::{Condition, Record, Spot};
use super::{Change, Problem};
use crate::app::{Hub, Lobby};
use crate::world::entities::{Entity, Orphan};

/// How often the ones that are out are looked at.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// How often what changed of them is written to the world file. It is written at once when one
/// is put away, wrecked or changed by a script.
const SAVE_EVERY: Duration = Duration::from_secs(60);
/// How far to the right of its owner a called vehicle stands, in metres.
const BESIDE: f32 = 4.0;

/// What the world shows of one.
struct Sight {
    condition: Condition,
    spot: Spot,
    plate: Option<Plate>,
    look: Option<romevi_session::VehicleLook>,
    /// Everything on it, once a game read it.
    fitted: Option<Vec<u32>>,
    empty: bool,
}

fn sight(world: &Lobby, id: EntityId) -> Option<Sight> {
    let entity = world.entities.get(id)?;
    let detail = entity.detail.vehicle_detail();
    let body = entity.body.unpack().ok()?;
    let share = |steps: Option<u8>, full: u8| steps.map(|steps| f32::from(steps) / f32::from(full));
    Some(Sight {
        condition: Condition {
            engine: body.engine,
            body: body.body,
            fuel: share(detail.fuel, FUEL_STEPS),
            dirt: share(detail.dirt, DIRT_STEPS),
            doors_off: detail.condition.doors_off,
            tyres_burst: detail.condition.tyres_burst,
            windows_gone: detail.condition.windows_gone,
            locked: entity.locked,
            destroyed: entity.dead(),
        },
        spot: Spot {
            position: entity.position(),
            heading: body.heading(),
            bucket: entity.bucket,
        },
        plate: detail.plate,
        look: world.vehicle_looks.get(id).cloned(),
        fitted: world.vehicle_parts.everything(id),
        empty: entity.seats.is_empty(),
    })
}

impl Hub {
    pub(crate) fn personal_entity(&self, id: u64) -> Option<EntityId> {
        self.personal().book().entity(id)
    }

    pub(crate) fn personal_of_entity(&self, entity: EntityId) -> Option<u64> {
        self.personal().book().of_entity(entity)
    }

    /// Takes vehicle `id` out of the book and into the world at `spot`, as `resource`'s.
    pub(crate) fn take_out_personal(
        &self,
        resource: &str,
        id: u64,
        spot: Spot,
    ) -> Result<EntityId, Problem> {
        let record = self.personal().book().may_go_out(id)?.clone();
        let body = Body::at(spot.position, spot.heading);
        let entity = self.create_vehicle(resource, record.model.cast_unsigned(), &body)?;
        if spot.bucket != 0 {
            let _ = self.set_entity_bucket(entity, spot.bucket);
        }
        self.dress(entity, &record);
        self.personal().book().went_out(id, entity);
        Ok(entity)
    }

    /// Vehicle `entity`, just made, looks and stands as `record` says. It was made a moment ago
    /// and everything was checked: a refusal means it is gone again, which the next look sees.
    fn dress(&self, entity: EntityId, record: &Record) {
        let _ = self.set_orphan(entity, Orphan::Keep);
        self.dress_plate(entity, record);
        if !record.fitted.is_empty() {
            let _ = self.restore_vehicle_parts(entity, (record.preset, record.fitted.clone()));
        }
        if record.look().is_some() {
            let _ = self.set_vehicle_look(entity, record.look());
        }
        self.dress_condition(entity, record);
        self.admit_to(entity, record.admitted());
    }

    fn dress_plate(&self, entity: EntityId, record: &Record) {
        if let Some(plate) = record.plate.as_ref().and_then(|text| Plate::new(text).ok()) {
            let _ = self.set_vehicle_plate(entity, plate);
        }
    }

    fn dress_condition(&self, entity: EntityId, record: &Record) {
        let condition = &record.condition;
        let parts = Take::parts(take::ENGINE_HEALTH | take::BODY_HEALTH);
        let _ = self.change_entity(entity, parts, |body| {
            body.engine = condition.engine;
            body.body = condition.body;
        });
        if let Some(level) = condition.fuel {
            let _ = self.set_vehicle_fuel(entity, level);
        }
        if let Some(level) = condition.dirt {
            let _ = self.set_vehicle_dirt(entity, level);
        }
        let broken = VehicleCondition {
            doors_off: condition.doors_off,
            tyres_burst: condition.tyres_burst,
            windows_gone: condition.windows_gone,
            repairs: 0,
        };
        let _ = self.set_vehicle_condition(entity, broken);
        let _ = self.lock_vehicle(entity, condition.locked);
    }

    /// `change`, made to `record`, for its vehicle in the world.
    pub(super) fn dress_part(&self, entity: EntityId, record: &Record, change: &Change) {
        match change {
            Change::Plate(_) => self.dress_plate(entity, record),
            Change::Parts { .. } => {
                let _ = self.set_vehicle_look(entity, record.look());
            }
            Change::Condition(condition) if condition.destroyed => {
                let _ = self.wreck_vehicle(entity);
            }
            Change::Condition(_) => self.dress_condition(entity, record),
            Change::Repair => {
                let _ = self.repair_vehicle(entity);
            }
            Change::Access(_) | Change::Owner { .. } => self.admit_to(entity, record.admitted()),
            Change::Name(_) | Change::Data(_) => {}
        }
    }

    fn admit_to(&self, entity: EntityId, admitted: Option<BTreeSet<String>>) {
        self.world(|world| world.entities.admit(entity, admitted.map(Arc::new)));
    }

    /// Vehicle `entity`, which stands in the world, becomes `record.owner`'s personal vehicle
    /// and stays where it is. Its model, looks and state are read from the world.
    pub(crate) fn add_personal_from(
        &self,
        entity: EntityId,
        mut record: Record,
    ) -> Result<u64, Problem> {
        if self.personal_of_entity(entity).is_some() {
            return Err(Problem::Taken);
        }
        let streets = |entity: &Entity| {
            (entity.kind == Kind::Vehicle).then(|| (entity.model, entity.ambient()))
        };
        let (model, ambient) = self
            .with_entity(entity, streets)
            .flatten()
            .ok_or(Problem::Gone)?;
        let seen = self
            .world(|world| sight(world, entity))
            .ok_or(Problem::Gone)?;
        if ambient {
            return Err(Problem::Street);
        }
        if seen.condition.destroyed {
            return Err(Problem::Destroyed);
        }
        record.model = model.cast_signed();
        record.plate = seen.plate.map(|plate| plate.as_str().to_owned());
        if let Some(look) = seen.look {
            (record.preset, record.parts) = (look.preset, look.parts);
        }
        record.fitted = seen.fitted.unwrap_or_default();
        (record.condition, record.place) = (seen.condition, Some(seen.spot));
        let admitted = record.admitted();
        let id = self.add_personal(record)?;
        self.personal().book().went_out(id, entity);
        let _ = self.set_orphan(entity, Orphan::Keep);
        self.admit_to(entity, admitted);
        Ok(id)
    }

    // Calls --------------------------------------------------------------------------------------

    /// Puts a call to the resources: its number. What can be refused now is.
    pub(crate) fn call_personal(&self, call: Call) -> Result<u64, Problem> {
        let mut book = self.personal().book();
        let record = book.record(call.vehicle).ok_or(Problem::Gone)?;
        if record.condition.destroyed {
            return Err(Problem::Destroyed);
        }
        book.call(call)
    }

    /// Carries out `call`, which every resource allowed: the vehicle in the world.
    pub(crate) fn answer_personal_call(&self, call: &Call) -> Result<EntityId, Problem> {
        let id = call.vehicle;
        let record = self.personal_record(id).ok_or(Problem::Gone)?;
        let spot = match call.spot {
            Some(spot) => spot,
            None => self.beside(&record.owner).ok_or(Problem::OwnerAway)?,
        };
        let entity = match self.personal_entity(id) {
            Some(entity) => {
                self.bring(entity, spot)?;
                entity
            }
            None => self.take_out_personal(&call.resource, id, spot)?,
        };
        let vehicle = json!({ "id": entity.get(), "kind": "vehicle", "model": record.model });
        self.personal()
            .book()
            .tell(hook::CALLED, vec![json!(id), vehicle, json!(call.how)]);
        Ok(entity)
    }

    /// The place beside `owner`, facing as they do.
    fn beside(&self, owner: &str) -> Option<Spot> {
        self.world(|world| {
            let player = world.player_of_key(owner)?;
            let position = world.pose(player)?.position();
            let (heading, _) = world.heading_and_velocity(player)?;
            let (sin, cos) = heading.to_radians().sin_cos();
            let [x, y, z] = position;
            Some(Spot {
                position: [x + cos * BESIDE, y + sin * BESIDE, z],
                heading,
                bucket: world.entities.bucket_of(player),
            })
        })
    }

    /// Vehicle `entity`, empty, to `spot`.
    fn bring(&self, entity: EntityId, spot: Spot) -> Result<(), Problem> {
        let seen = self
            .world(|world| sight(world, entity))
            .ok_or(Problem::Gone)?;
        if seen.condition.destroyed {
            return Err(Problem::Destroyed);
        }
        if !seen.empty {
            return Err(Problem::Occupied);
        }
        if seen.spot.bucket != spot.bucket {
            self.set_entity_bucket(entity, spot.bucket)?;
        }
        self.place_entity(entity, spot.position)?;
        self.change_entity(entity, Take::parts(take::HEADING), |body| {
            body.rotation = [0.0, 0.0, spot.heading];
        })?;
        Ok(())
    }

    // Looked after -------------------------------------------------------------------------------

    /// Writes down in the book how vehicle `id`, when it is out, stands now.
    pub(super) fn look_at_personal(&self, id: u64) {
        if let Some(entity) = self.personal_entity(id) {
            self.look_at(id, entity);
        }
    }

    /// [`Hub::look_at_personal`]; what was seen, none when it is not in the world any more.
    fn look_at(&self, id: u64, entity: EntityId) -> Option<Sight> {
        let seen = self.world(|world| sight(world, entity))?;
        let mut book = self.personal().book();
        book.seen(id, seen.condition.clone(), seen.spot);
        // A script changed these on the vehicle itself, or its game read the plate it has.
        if let Some(plate) = &seen.plate {
            let _ = book.edit(id, Some("plate"), |record| {
                record.plate = Some(plate.as_str().to_owned());
            });
        }
        let (preset, parts) = seen
            .look
            .as_ref()
            .map_or((0, Vec::new()), |look| (look.preset, look.parts.clone()));
        // The first reading is how it came, no change.
        let known = book
            .record(id)
            .is_some_and(|record| !record.fitted.is_empty());
        let fitted = seen.fitted.clone().unwrap_or_default();
        if !known && !fitted.is_empty() {
            let _ = book.edit(id, None, |record| record.fitted.clone_from(&fitted));
        }
        let _ = book.edit(id, Some("parts"), |record| {
            (record.preset, record.parts) = (preset, parts);
            if !fitted.is_empty() {
                record.fitted = fitted;
            }
        });
        drop(book);
        Some(seen)
    }

    /// Puts vehicle `id` away as it stands now: `why` is `stored` or `owner-left`. False when it
    /// was not out.
    pub(crate) fn store_personal(&self, id: u64, why: &str) -> Result<bool, Problem> {
        if self.personal().book().record(id).is_none() {
            return Err(Problem::Gone);
        }
        let Some(entity) = self.personal_entity(id) else {
            return Ok(false);
        };
        self.look_at(id, entity);
        self.put_down(id, hook::STORED, vec![json!(id), json!(why)]);
        self.delete_entity(entity);
        Ok(true)
    }

    /// Vehicle `id` is no longer one that is out: written down, and told by `hook`.
    fn put_down(&self, id: u64, hook: &'static str, args: Vec<serde_json::Value>) {
        let mut book = self.personal().book();
        book.came_in(id);
        book.tell(hook, args);
        drop(book);
        self.personal().save(id);
    }

    /// Vehicle `entity` is nobody's any more: deleted, or an ordinary vehicle of the world.
    pub(super) fn let_go(&self, entity: EntityId, leave_there: bool) {
        if leave_there {
            self.admit_to(entity, None);
            let _ = self.set_orphan(entity, Orphan::WhenAbandoned);
        } else {
            self.delete_entity(entity);
        }
    }

    /// Once a second: how the ones that are out stand, which are wrecked or gone, and which lost
    /// their owner. Once a minute what changed is written down.
    pub(crate) fn personal_vehicles_maintain(&self, now: Instant) {
        let since = |last: Option<Instant>| last.map(|last| now.saturating_duration_since(last));
        {
            let mut book = self.personal().book();
            if since(book.looked).is_some_and(|since| since < LOOK_EVERY) {
                return;
            }
            book.looked = Some(now);
        }
        self.look_after_personal();
        let mut book = self.personal().book();
        if since(book.saved).is_none_or(|since| since >= SAVE_EVERY) {
            book.saved = Some(now);
            let unsaved = book.unsaved();
            drop(book);
            unsaved.into_iter().for_each(|id| self.personal().save(id));
        }
    }

    fn look_after_personal(&self) {
        let out = self.personal().book().all_out();
        let mut occupied = BTreeSet::new();
        for (id, entity, _) in out {
            match self.look_at(id, entity) {
                None => self.put_down(id, hook::STORED, vec![json!(id), json!("gone")]),
                Some(seen) if seen.condition.destroyed => {
                    self.put_down(id, hook::DESTROYED, vec![json!(id)]);
                    // The wreck leaves the world as any other does.
                    self.let_go(entity, true);
                }
                Some(seen) if !seen.empty => {
                    occupied.insert(id);
                }
                Some(_) => {}
            }
        }
        let present = self.world(|world| world.owner_keys());
        let (out, passing) = self.personal().book().left_behind(&present);
        for id in out.into_iter().filter(|id| !occupied.contains(id)) {
            let _ = self.store_personal(id, "owner-left");
        }
        for id in passing {
            self.personal().book().remove(id, "owner-left");
        }
    }

    /// The server closes: every one that is out is written down as it stands.
    pub(crate) fn close_personal_vehicles(&self) {
        let out = self.personal().book().all_out();
        for (id, entity, _) in out {
            self.look_at(id, entity);
            self.personal().save(id);
        }
    }
}
