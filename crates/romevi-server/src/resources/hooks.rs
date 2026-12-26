// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The bridge that fires the entity classes' hooks (`Entity.OnCreated`, `Ped.OnDamaged`...) from
//! what the server tells and asks the resources: each event read once into a [`Notice`], the
//! notice turned into its hook's arguments, with every entity as a reference `{ id, kind, model }`
//! that stays readable after the entity is gone.

use super::api::entity::{entity, kind_word};
use crate::app::Hub;
use crate::world::{objects, peds, vehicles};
use romevi_script::Runtime;
use romevi_session::resource::Event;
use serde_json::{Value as Json, json};
use std::collections::HashMap;

/// Fires the entity hooks from the events the server hands the resources. It remembers what each
/// entity was, so a hook about an entity that is gone still says what it was.
#[derive(Default)]
pub(crate) struct EntityHooks {
    known: HashMap<u64, (&'static str, i64)>,
}

/// The kind words entities have, as `&'static str`.
fn static_kind(kind: &str) -> Option<&'static str> {
    ["vehicle", "ped", "object", "pickup", "door"]
        .into_iter()
        .find(|known| *known == kind)
}

/// What the server tells or asks the resources about an entity, read from its event (the wire
/// keeps the event; this is its shape inside the server). Ids a hook needs but the event lacks are
/// none, and fields a hook hands over as they came are JSON (`null` when missing).
#[derive(Debug, PartialEq)]
enum Notice {
    EntityCreated {
        entity: u64,
        kind: Option<&'static str>,
        model: i64,
        creator: Json,
    },
    EntityRemoved {
        entity: u64,
        reason: Json,
    },
    SimulatorChanged {
        entity: Option<u64>,
        simulator: Json,
        previous: Json,
    },
    VehicleProposed {
        model: Json,
        position: Json,
        heading: Json,
    },
    EnteringVehicle {
        vehicle: Option<u64>,
        seat: Json,
    },
    EnteredVehicle {
        vehicle: Option<u64>,
        seat: Json,
        from: Json,
    },
    LeftVehicle {
        vehicle: Option<u64>,
        seat: Json,
    },
    PedLeftVehicle {
        vehicle: Option<u64>,
        ped: Option<u64>,
        seat: Json,
    },
    VehicleDestroyed {
        vehicle: Option<u64>,
    },
    PlateChanged {
        vehicle: Option<u64>,
        plate: Json,
        previous: Json,
    },
    ConditionChanged {
        vehicle: Option<u64>,
        condition: Json,
        previous: Json,
    },
    AlarmChanged {
        vehicle: Option<u64>,
        on: Json,
        reason: Json,
    },
    Detached {
        entity: Option<u64>,
        target: Option<u64>,
        reason: Json,
    },
    PedDamaged {
        ped: Option<u64>,
        attacker: Option<u64>,
        weapon: Json,
        damage: Json,
        health: Json,
        armour_damage: Json,
        armour: Json,
        bone: Json,
        part: Json,
    },
    PedDied {
        ped: Option<u64>,
        killer: Option<u64>,
        weapon: Json,
        bone: Json,
        part: Json,
    },
    PedTaskEnded {
        ped: Option<u64>,
        task: Json,
        number: Json,
    },
    PedRevived {
        ped: Option<u64>,
    },
    PickingUp {
        pickup: Option<u64>,
    },
    PickupCollected {
        pickup: Option<u64>,
    },
    PickupRespawned {
        pickup: Option<u64>,
    },
}

/// An event's first argument, read field by field.
struct Body<'a>(&'a Json);

impl Body<'_> {
    fn id(&self, field: &str) -> Option<u64> {
        self.0.get(field).and_then(Json::as_u64)
    }

    fn field(&self, field: &str) -> Json {
        self.0.get(field).cloned().unwrap_or(Json::Null)
    }
}

impl Notice {
    /// The notice an event is; none for an event no entity hook hears, or one without a body.
    fn read(event: &Event) -> Option<Self> {
        let body = Body(event.args.first()?);
        let name = event.name.as_str();
        Self::lifetime(name, &body)
            .or_else(|| Self::vehicle(name, &body))
            .or_else(|| Self::ped(name, &body))
            .or_else(|| Self::pickup(name, &body))
    }

    fn lifetime(name: &str, body: &Body) -> Option<Self> {
        Some(match name {
            vehicles::CREATED => Self::EntityCreated {
                entity: body.id("entity")?,
                kind: body
                    .0
                    .get("kind")
                    .and_then(Json::as_str)
                    .and_then(static_kind),
                model: body.0.get("model").and_then(Json::as_i64).unwrap_or(0),
                creator: match body.0.get("creator") {
                    Some(Json::Number(player)) => json!(player),
                    Some(Json::String(name)) => json!(name),
                    _ => Json::Null,
                },
            },
            vehicles::REMOVED => Self::EntityRemoved {
                entity: body.id("entity")?,
                reason: body.field("reason"),
            },
            vehicles::SIMULATOR => Self::SimulatorChanged {
                entity: body.id("entity"),
                simulator: body.field("simulator"),
                previous: body.field("previous"),
            },
            crate::world::fastenings::ENTITY_DETACHED => Self::Detached {
                entity: body.id("entity"),
                target: body.id("target"),
                reason: body.field("reason"),
            },
            _ => return None,
        })
    }

    fn vehicle(name: &str, body: &Body) -> Option<Self> {
        let vehicle = body.id("vehicle");
        Some(match name {
            vehicles::VEHICLE_PROPOSED => Self::VehicleProposed {
                model: body.field("model"),
                position: body.field("position"),
                heading: body.field("heading"),
            },
            vehicles::ENTERING => Self::EnteringVehicle {
                vehicle,
                seat: body.field("seat"),
            },
            vehicles::ENTERED => Self::EnteredVehicle {
                vehicle,
                seat: body.field("seat"),
                from: body.field("from"),
            },
            vehicles::LEFT => Self::LeftVehicle {
                vehicle,
                seat: body.field("seat"),
            },
            peds::PED_LEFT_VEHICLE => Self::PedLeftVehicle {
                vehicle,
                ped: body.id("ped"),
                seat: body.field("seat"),
            },
            vehicles::DESTROYED => Self::VehicleDestroyed { vehicle },
            vehicles::PLATE_CHANGED => Self::PlateChanged {
                vehicle,
                plate: body.field("plate"),
                previous: body.field("previous"),
            },
            vehicles::CONDITION_CHANGED => Self::ConditionChanged {
                vehicle,
                condition: body.field("condition"),
                previous: body.field("previous"),
            },
            vehicles::ALARM_CHANGED => Self::AlarmChanged {
                vehicle,
                on: body.field("on"),
                reason: body.field("reason"),
            },
            _ => return None,
        })
    }

    fn ped(name: &str, body: &Body) -> Option<Self> {
        let ped = body.id("ped");
        Some(match name {
            peds::PED_DAMAGED => Self::PedDamaged {
                ped,
                attacker: body.id("attacker"),
                weapon: body.field("weapon"),
                damage: body.field("damage"),
                health: body.field("health"),
                armour_damage: body.field("armourDamage"),
                armour: body.field("armour"),
                bone: body.field("bone"),
                part: body.field("part"),
            },
            peds::PED_DIED => Self::PedDied {
                ped,
                killer: body.id("killer"),
                weapon: body.field("weapon"),
                bone: body.field("bone"),
                part: body.field("part"),
            },
            peds::TASK_ENDED => Self::PedTaskEnded {
                ped,
                task: body.field("task"),
                number: body.field("number"),
            },
            peds::PED_REVIVED => Self::PedRevived { ped },
            _ => return None,
        })
    }

    fn pickup(name: &str, body: &Body) -> Option<Self> {
        let pickup = body.id("pickup");
        Some(match name {
            objects::PICKING_UP => Self::PickingUp { pickup },
            objects::COLLECTED => Self::PickupCollected { pickup },
            objects::RESPAWNED => Self::PickupRespawned { pickup },
            _ => return None,
        })
    }

    /// The hook the notice fires.
    fn hook(&self) -> &'static str {
        match self {
            Self::EntityCreated { .. } => "Entity.OnCreated",
            Self::EntityRemoved { .. } => "Entity.OnRemoved",
            Self::SimulatorChanged { .. } => "Entity.OnSimulatorChanged",
            Self::Detached { .. } => "Entity.OnDetached",
            Self::VehicleProposed { .. } => "Vehicle.OnProposed",
            Self::EnteringVehicle { .. } => "Vehicle.OnEntering",
            Self::EnteredVehicle { .. } => "Vehicle.OnEntered",
            Self::LeftVehicle { .. } => "Vehicle.OnLeft",
            Self::PedLeftVehicle { .. } => "Vehicle.OnPedLeft",
            Self::VehicleDestroyed { .. } => "Vehicle.OnDestroyed",
            Self::PlateChanged { .. } => "Vehicle.OnPlateChanged",
            Self::ConditionChanged { .. } => "Vehicle.OnConditionChanged",
            Self::AlarmChanged { .. } => "Vehicle.OnAlarmChanged",
            Self::PedDamaged { .. } => "Ped.OnDamaged",
            Self::PedDied { .. } => "Ped.OnDied",
            Self::PedTaskEnded { .. } => "Ped.OnTaskEnded",
            Self::PedRevived { .. } => "Ped.OnRevived",
            Self::PickingUp { .. } => "Pickup.OnPickingUp",
            Self::PickupCollected { .. } => "Pickup.OnCollected",
            Self::PickupRespawned { .. } => "Pickup.OnRespawned",
        }
    }
}

impl EntityHooks {
    /// What entity `id` is: from the registry while it is there, else as remembered.
    fn what(&mut self, shared: Option<&Hub>, id: u64) -> Option<(&'static str, i64)> {
        let now = entity(id)
            .and_then(|entity| shared?.with_entity(entity, |e| (kind_word(e), e.model as i64)));
        if let Some(now) = now {
            self.known.insert(id, now);
            return Some(now);
        }
        self.known.get(&id).copied()
    }

    /// An entity as a hook's argument: `{ id, kind, model }`; nil for none, and for a door.
    fn reference(&mut self, shared: Option<&Hub>, id: Option<u64>) -> Option<Json> {
        let id = id.filter(|id| *id != 0)?;
        match self.what(shared, id) {
            Some(("door", _)) => None,
            Some((kind, model)) => Some(json!({"id": id, "kind": kind, "model": model})),
            None => Some(json!({"id": id})),
        }
    }

    /// A player's id or an entity's, as a hook's argument: the id, or an entity's reference.
    fn someone(&mut self, shared: Option<&Hub>, id: Option<u64>) -> Json {
        match id.filter(|id| *id != 0) {
            Some(id) if entity(id).is_some() => {
                self.reference(shared, Some(id)).unwrap_or(Json::Null)
            }
            Some(id) => json!(id),
            None => Json::Null,
        }
    }

    /// The hook a notice is told to, and its arguments; none when it is about a door or an
    /// entity it needs is not given. Keeps what it learns of entities.
    fn translate(
        &mut self,
        shared: Option<&Hub>,
        notice: Notice,
        source: u64,
    ) -> Option<(&'static str, Vec<Json>)> {
        let player = if source == 0 {
            Json::Null
        } else {
            json!(source)
        };
        let hook = notice.hook();
        let arguments = match notice {
            Notice::EntityCreated { .. } | Notice::EntityRemoved { .. } => {
                self.lifetime(shared, notice)?
            }
            Notice::SimulatorChanged {
                entity,
                simulator,
                previous,
            } => vec![self.reference(shared, entity)?, simulator, previous],
            Notice::Detached {
                entity,
                target,
                reason,
            } => vec![
                self.reference(shared, entity)?,
                self.someone(shared, target),
                reason,
            ],
            Notice::VehicleProposed {
                model,
                position,
                heading,
            } => vec![
                player,
                json!({"model": model, "position": position, "heading": heading}),
            ],
            Notice::EnteringVehicle { .. }
            | Notice::EnteredVehicle { .. }
            | Notice::LeftVehicle { .. }
            | Notice::PedLeftVehicle { .. }
            | Notice::VehicleDestroyed { .. }
            | Notice::PlateChanged { .. }
            | Notice::ConditionChanged { .. }
            | Notice::AlarmChanged { .. } => self.vehicle(shared, notice, player)?,
            Notice::PedDamaged { .. }
            | Notice::PedDied { .. }
            | Notice::PedTaskEnded { .. }
            | Notice::PedRevived { .. } => self.ped(shared, notice)?,
            Notice::PickingUp { pickup } | Notice::PickupCollected { pickup } => {
                vec![self.reference(shared, pickup)?, player]
            }
            Notice::PickupRespawned { pickup } => vec![self.reference(shared, pickup)?],
        };
        Some((hook, arguments))
    }

    /// `Entity.OnCreated` and `Entity.OnRemoved`: the entity is learnt first, forgotten last.
    fn lifetime(&mut self, shared: Option<&Hub>, notice: Notice) -> Option<Vec<Json>> {
        match notice {
            Notice::EntityCreated {
                entity,
                kind,
                model,
                creator,
            } => {
                if let Some(kind) = kind {
                    self.known.entry(entity).or_insert((kind, model));
                }
                Some(vec![self.reference(shared, Some(entity))?, creator])
            }
            Notice::EntityRemoved { entity, reason } => {
                let reference = self.reference(None, Some(entity));
                self.known.remove(&entity);
                Some(vec![reference?, reason])
            }
            _ => None,
        }
    }

    /// The vehicles' hooks: the vehicle first, then who.
    fn vehicle(&mut self, shared: Option<&Hub>, notice: Notice, player: Json) -> Option<Vec<Json>> {
        Some(match notice {
            Notice::EnteringVehicle { vehicle, seat } | Notice::LeftVehicle { vehicle, seat } => {
                vec![self.reference(shared, vehicle)?, player, seat]
            }
            Notice::EnteredVehicle {
                vehicle,
                seat,
                from,
            } => vec![self.reference(shared, vehicle)?, player, seat, from],
            Notice::PedLeftVehicle { vehicle, ped, seat } => vec![
                self.reference(shared, vehicle)?,
                self.reference(shared, ped)?,
                seat,
            ],
            Notice::VehicleDestroyed { vehicle } => vec![self.reference(shared, vehicle)?],
            Notice::PlateChanged {
                vehicle,
                plate,
                previous,
            } => vec![self.reference(shared, vehicle)?, plate, previous],
            Notice::ConditionChanged {
                vehicle,
                condition,
                previous,
            } => vec![self.reference(shared, vehicle)?, condition, previous],
            Notice::AlarmChanged {
                vehicle,
                on,
                reason,
            } => vec![self.reference(shared, vehicle)?, on, reason, player],
            _ => return None,
        })
    }

    /// The peds' hooks: the ped, then what happened to it.
    fn ped(&mut self, shared: Option<&Hub>, notice: Notice) -> Option<Vec<Json>> {
        Some(match notice {
            Notice::PedDamaged {
                ped,
                attacker,
                weapon,
                damage,
                health,
                armour_damage,
                armour,
                bone,
                part,
            } => {
                let ped = self.reference(shared, ped)?;
                let attacker = self.someone(shared, attacker);
                let hit = json!({
                    "attacker": attacker,
                    "weapon": weapon,
                    "damage": damage,
                    "health": health,
                    "armourDamage": armour_damage,
                    "armour": armour,
                    "bone": bone,
                    "part": part,
                });
                vec![ped, hit]
            }
            Notice::PedDied {
                ped,
                killer,
                weapon,
                bone,
                part,
            } => {
                let ped = self.reference(shared, ped)?;
                let killer = self.someone(shared, killer);
                let death = json!({
                    "killer": killer,
                    "weapon": weapon,
                    "bone": bone,
                    "part": part,
                });
                vec![ped, death]
            }
            Notice::PedTaskEnded { ped, task, number } => {
                vec![self.reference(shared, ped)?, task, number]
            }
            Notice::PedRevived { ped } => vec![self.reference(shared, ped)?],
            _ => return None,
        })
    }

    /// The server told the resources `event` (with `source` the player concerned): fire its
    /// hook.
    pub(crate) fn told(
        &mut self,
        runtime: &mut Runtime,
        shared: Option<&Hub>,
        event: &Event,
        source: u64,
    ) {
        if let Some((hook, args)) =
            Notice::read(event).and_then(|notice| self.translate(shared, notice, source))
            && runtime.listens_to(hook)
        {
            runtime.fire(hook, &args);
        }
    }

    /// The server asks the resources about `event` (a hook that asks): whether it is allowed.
    pub(crate) fn asked(
        &mut self,
        runtime: &mut Runtime,
        shared: Option<&Hub>,
        event: &Event,
        source: u64,
    ) -> bool {
        match Notice::read(event).and_then(|notice| self.translate(shared, notice, source)) {
            Some((hook, args)) if runtime.listens_to(hook) => runtime.fire(hook, &args),
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests;
