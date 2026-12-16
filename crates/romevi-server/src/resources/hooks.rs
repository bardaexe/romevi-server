// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The bridge that fires the entity classes' hooks (`Entity.OnCreated`, `Ped.OnDamaged`...) from
//! what the server tells and asks the resources, with every entity as a reference
//! `{ id, kind, model }` that stays readable after the entity is gone.

use super::api::entity::{entity, kind_word};
use crate::app::Hub;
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

    /// The hook an event is told to, and its arguments; none when it has none or it is about a
    /// door. Keeps what it learns of entities.
    fn translate(
        &mut self,
        shared: Option<&Hub>,
        event: &Event,
        source: u64,
    ) -> Option<(&'static str, Vec<Json>)> {
        let body = event.args.first()?;
        let number = |field: &str| body.get(field).and_then(Json::as_u64);
        let field = |field: &str| body.get(field).cloned().unwrap_or(Json::Null);
        let player = if source == 0 {
            Json::Null
        } else {
            json!(source)
        };
        let told = match event.name.as_str() {
            "romevi:entityCreated" => {
                let id = number("entity")?;
                if let Some(kind) = body
                    .get("kind")
                    .and_then(Json::as_str)
                    .and_then(static_kind)
                {
                    let model = body.get("model").and_then(Json::as_i64).unwrap_or(0);
                    self.known.entry(id).or_insert((kind, model));
                }
                let entity = self.reference(shared, Some(id))?;
                let creator = match body.get("creator") {
                    Some(Json::Number(player)) => json!(player),
                    Some(Json::String(name)) => json!(name),
                    _ => Json::Null,
                };
                ("Entity.OnCreated", vec![entity, creator])
            }
            "romevi:entityRemoved" => {
                let id = number("entity")?;
                let entity = self.reference(None, Some(id));
                self.known.remove(&id);
                ("Entity.OnRemoved", vec![entity?, field("reason")])
            }
            "romevi:entitySimulatorChanged" => (
                "Entity.OnSimulatorChanged",
                vec![
                    self.reference(shared, number("entity"))?,
                    field("simulator"),
                    field("previous"),
                ],
            ),
            "romevi:vehicleProposed" => (
                "Vehicle.OnProposed",
                vec![
                    player,
                    json!({"model": field("model"), "position": field("position"), "heading": field("heading")}),
                ],
            ),
            "romevi:enteringVehicle" => (
                "Vehicle.OnEntering",
                vec![
                    self.reference(shared, number("vehicle"))?,
                    player,
                    field("seat"),
                ],
            ),
            "romevi:enteredVehicle" => (
                "Vehicle.OnEntered",
                vec![
                    self.reference(shared, number("vehicle"))?,
                    player,
                    field("seat"),
                    field("from"),
                ],
            ),
            "romevi:leftVehicle" => (
                "Vehicle.OnLeft",
                vec![
                    self.reference(shared, number("vehicle"))?,
                    player,
                    field("seat"),
                ],
            ),
            "romevi:pedLeftVehicle" => (
                "Vehicle.OnPedLeft",
                vec![
                    self.reference(shared, number("vehicle"))?,
                    self.reference(shared, number("ped"))?,
                    field("seat"),
                ],
            ),
            "romevi:vehicleDestroyed" => (
                "Vehicle.OnDestroyed",
                vec![self.reference(shared, number("vehicle"))?],
            ),
            "romevi:pedDamaged" => {
                let ped = self.reference(shared, number("ped"))?;
                let attacker = self.someone(shared, number("attacker"));
                let hit = json!({
                    "attacker": attacker,
                    "weapon": field("weapon"),
                    "damage": field("damage"),
                    "health": field("health"),
                    "bone": field("bone"),
                    "part": field("part"),
                });
                ("Ped.OnDamaged", vec![ped, hit])
            }
            "romevi:pedDied" => {
                let ped = self.reference(shared, number("ped"))?;
                let killer = self.someone(shared, number("killer"));
                let death = json!({
                    "killer": killer,
                    "weapon": field("weapon"),
                    "bone": field("bone"),
                    "part": field("part"),
                });
                ("Ped.OnDied", vec![ped, death])
            }
            "romevi:pedTaskEnded" => (
                "Ped.OnTaskEnded",
                vec![
                    self.reference(shared, number("ped"))?,
                    field("task"),
                    field("number"),
                ],
            ),
            "romevi:pickingUp" => (
                "Pickup.OnPickingUp",
                vec![self.reference(shared, number("pickup"))?, player],
            ),
            "romevi:pickupCollected" => (
                "Pickup.OnCollected",
                vec![self.reference(shared, number("pickup"))?, player],
            ),
            "romevi:pickupRespawned" => (
                "Pickup.OnRespawned",
                vec![self.reference(shared, number("pickup"))?],
            ),
            _ => return None,
        };
        Some(told)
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
        if let Some((hook, args)) = self.translate(shared, event, source)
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
        match self.translate(shared, event, source) {
            Some((hook, args)) if runtime.listens_to(hook) => runtime.fire(hook, &args),
            _ => true,
        }
    }
}
