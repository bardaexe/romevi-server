//! Server-issued identities and fenced simulation ownership; no title handles.
use crate::{Connection, Error, resource};
use serde::{Deserialize, Serialize};
pub mod actors;
pub mod link;
pub const MAX_ENTITIES: usize = 512;
pub const MAX_VISIBLE: usize = 24;
pub const MAX_REPORTS: usize = 8;
pub const INTEREST: f32 = 180.0;
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Pedestrian,
    Vehicle,
    Police,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Task {
    Wander,
    Drive,
    Parked,
    Hold,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Pose {
    pub position: [f32; 3],
    pub heading: f32,
    pub velocity: [f32; 3],
}
impl Pose {
    pub fn valid(&self) -> bool {
        self.position
            .iter()
            .all(|n| n.is_finite() && n.abs() <= 30000.0)
            && self.heading.is_finite()
            && self.heading.abs() <= std::f32::consts::TAU
            && self
                .velocity
                .iter()
                .all(|n| n.is_finite() && n.abs() <= 120.0)
    }
    pub fn distance_squared(&self, other: [f32; 3]) -> f32 {
        self.position
            .iter()
            .zip(other)
            .map(|(a, b)| (a - b).powi(2))
            .sum()
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Spawn {
    pub key: String,
    pub kind: Kind,
    pub model: u64,
    pub pose: Pose,
    pub task: Task,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver_model: Option<u64>,
}
fn valid_task(kind: Kind, task: Task, driver: Option<u64>) -> bool {
    match (kind, task, driver) {
        (Kind::Vehicle, Task::Drive, Some(model)) => model != 0,
        (Kind::Vehicle, Task::Parked | Task::Hold, None) => true,
        (Kind::Pedestrian | Kind::Police, Task::Wander | Task::Hold, None) => true,
        _ => false,
    }
}
impl Spawn {
    pub fn valid(&self) -> bool {
        !self.key.is_empty()
            && self.key.len() <= 64
            && self
                .key
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            && self.model != 0
            && self.pose.valid()
            && valid_task(self.kind, self.task, self.driver_model)
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Entity {
    pub id: u64,
    pub kind: Kind,
    pub model: u64,
    pub pose: Pose,
    pub task: Task,
    pub owner: Option<u64>,
    pub generation: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver_model: Option<u64>,
}
impl Entity {
    pub fn valid(&self) -> bool {
        self.id != 0
            && self.generation != 0
            && self.model != 0
            && self.pose.valid()
            && valid_task(self.kind, self.task, self.driver_model)
    }
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub id: u64,
    pub generation: u64,
    pub sequence: u64,
    pub pose: Pose,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Update {
    pub world: String,
    pub capabilities: u8,
    pub reports: Vec<Report>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub world: String,
    pub revision: u64,
    pub entities: Vec<Entity>,
}
pub const PEDESTRIANS: u8 = 1;
pub const VEHICLES: u8 = 2;
pub const POLICE: u8 = 4;
pub fn capability(kind: Kind) -> u8 {
    match kind {
        Kind::Pedestrian => PEDESTRIANS,
        Kind::Vehicle => VEHICLES,
        Kind::Police => POLICE,
    }
}
impl Connection {
    /// Reliable initial implementation. The DTOs also fence lossy/late reports.
    pub fn world_entities(&mut self, update: &Update) -> Result<State, Error> {
        if update.reports.len() > MAX_REPORTS {
            return Err(Error::BadFrame);
        }
        if let Some(datagrams) = self
            .datagrams
            .as_mut()
            .filter(|datagrams| !datagrams.expired())
        {
            let mut reports = update.reports.clone();
            let count = reports.len();
            if count > 0 {
                reports.rotate_left(datagrams.entity_cursor % count);
            }
            reports.truncate(4);
            let mut batch = Update {
                world: update.world.clone(),
                capabilities: update.capabilities,
                reports,
            };
            loop {
                let frame = format!(
                    "WORLD {}",
                    resource::encode(&serde_json::to_vec(&batch).map_err(|_| Error::BadFrame)?)
                );
                if frame.len() <= crate::datagram::CHUNK {
                    if datagrams.send(crate::datagram::ENTITIES, &frame)? {
                        datagrams.entity_cursor =
                            datagrams.entity_cursor.wrapping_add(batch.reports.len());
                    }
                    return Ok(datagrams
                        .world
                        .clone()
                        .filter(|state| state.world == update.world)
                        .unwrap_or(State {
                            world: update.world.clone(),
                            revision: 0,
                            entities: Vec::new(),
                        }));
                }
                if batch.reports.pop().is_none() {
                    return Err(Error::BadFrame);
                }
            }
        }
        let payload = serde_json::to_vec(update).map_err(|_| Error::BadFrame)?;
        let frame = format!("WORLD {}", resource::encode(&payload));
        self.wire.write(&frame)?;
        let response = self.wire.read()?;
        let mut parts = response.split_whitespace();
        match parts.next() {
            Some("ERROR") => return Err(Error::from_code(parts.next().ok_or(Error::BadFrame)?)),
            Some("WORLD") => {}
            _ => return Err(Error::BadFrame),
        }
        let payload = parts.next().ok_or(Error::BadFrame)?;
        if parts.next().is_some() {
            return Err(Error::BadFrame);
        }
        let state: State =
            serde_json::from_slice(&resource::decode(payload)?).map_err(|_| Error::BadFrame)?;
        if state.world != update.world
            || state.entities.len() > MAX_VISIBLE
            || state.entities.iter().any(|entity| !entity.valid())
        {
            return Err(Error::BadFrame);
        }
        Ok(state)
    }
}
