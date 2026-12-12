use romevi_session::{
    Error, resource,
    shared_world::entities::{self as wire, Entity, Kind, Spawn, State, Update},
};
use rusqlite::{Connection, params};
use std::{
    collections::BTreeMap,
    path::Path,
    time::{Duration, Instant},
};
#[cfg(test)]
mod tests;

const LEASE: Duration = Duration::from_secs(3);
const SAVE_INTERVAL: Duration = Duration::from_secs(2);
struct Peer {
    capabilities: u8,
    seen: Instant,
}
struct Record {
    entity: Entity,
    sequence: u64,
    accepted: Instant,
    assigned: Instant,
    saved: Instant,
    dirty: bool,
}
pub(super) struct Store {
    db: Connection,
    records: BTreeMap<u64, Record>,
    peers: BTreeMap<u64, Peer>,
    revision: u64,
    resource_owners: std::collections::BTreeSet<String>,
}
impl Store {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        let db = Connection::open(path)?;
        db.busy_timeout(Duration::from_secs(1))?;
        db.execute_batch("CREATE TABLE IF NOT EXISTS world_entities (id INTEGER PRIMARY KEY AUTOINCREMENT,spawn_key TEXT UNIQUE NOT NULL,data TEXT NOT NULL)")?;
        let now = Instant::now();
        let mut records = BTreeMap::new();
        {
            let mut query = db.prepare("SELECT id,data FROM world_entities ORDER BY id")?;
            let rows = query.query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (stored_id, data) = row?;
                let id = u64::try_from(stored_id)?;
                let mut entity: Entity = serde_json::from_str(&data)?;
                anyhow::ensure!(
                    entity.id == id && entity.valid(),
                    "invalid persisted entity"
                );
                entity.owner = None;
                entity.generation = entity
                    .generation
                    .checked_add(1)
                    .ok_or_else(|| anyhow::anyhow!("ownership generation exhausted"))?;
                records.insert(
                    id,
                    Record {
                        entity,
                        sequence: 0,
                        accepted: now,
                        assigned: now,
                        saved: now,
                        dirty: true,
                    },
                );
            }
        }
        anyhow::ensure!(
            records.len() <= wire::MAX_ENTITIES,
            "world entity budget exceeded"
        );
        let resource_owners = {
            let mut query = db.prepare(
                "SELECT spawn_key FROM world_entities WHERE substr(spawn_key,1,4)='lua/'",
            )?;
            query
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        }
        .into_iter()
        .filter_map(|key| key.split('/').nth(1).map(str::to_owned))
        .collect();
        let mut store = Self {
            db,
            records,
            peers: BTreeMap::new(),
            revision: 1,
            resource_owners,
        };
        store.flush(true, now)?;
        Ok(store)
    }
    /// Only operator-provided measured spawns enter the table. Clients cannot
    /// choose model IDs, mint entities or import their single-player traffic.
    pub fn seed(&mut self, spawns: &[Spawn]) -> anyhow::Result<()> {
        anyhow::ensure!(
            spawns.len() <= wire::MAX_ENTITIES && spawns.iter().all(Spawn::valid),
            "invalid population catalog"
        );
        let mut keys = std::collections::BTreeSet::new();
        anyhow::ensure!(
            spawns.iter().all(|spawn| keys.insert(&spawn.key)),
            "duplicate population key"
        );
        let now = Instant::now();
        let tx = self.db.transaction()?;
        let mut additions = Vec::new();
        for spawn in spawns {
            let existing: Option<i64> = {
                use rusqlite::OptionalExtension;
                tx.query_row(
                    "SELECT id FROM world_entities WHERE spawn_key=?",
                    [&spawn.key],
                    |row| row.get(0),
                )
                .optional()?
            };
            if let Some(id) = existing {
                let id = u64::try_from(id)?;
                let record = self
                    .records
                    .get(&id)
                    .ok_or_else(|| anyhow::anyhow!("stored population key has no entity"))?;
                anyhow::ensure!(
                    record.entity.kind == spawn.kind
                        && record.entity.model == spawn.model
                        && record.entity.task == spawn.task
                        && record.entity.driver_model == spawn.driver_model,
                    "population key changed kind, model, driver or task; use a new key"
                );
                continue;
            }
            anyhow::ensure!(
                self.records.len() + additions.len() < wire::MAX_ENTITIES,
                "world entity budget exceeded"
            );
            tx.execute(
                "INSERT INTO world_entities(spawn_key,data) VALUES (?,?)",
                params![spawn.key, "{}"],
            )?;
            let id = u64::try_from(tx.last_insert_rowid())?;
            let entity = Entity {
                id,
                kind: spawn.kind,
                model: spawn.model,
                pose: spawn.pose,
                task: spawn.task,
                driver_model: spawn.driver_model,
                owner: None,
                generation: 1,
            };
            tx.execute(
                "UPDATE world_entities SET data=? WHERE id=?",
                params![serde_json::to_string(&entity)?, i64::try_from(id)?],
            )?;
            additions.push((
                id,
                Record {
                    entity,
                    sequence: 0,
                    accepted: now,
                    assigned: now,
                    saved: now,
                    dirty: false,
                },
            ));
        }
        tx.commit()?;
        self.records.extend(additions);
        Ok(())
    }
    /// Replace only one trusted server resource's population. Persistent cars
    /// and other resources' entities cannot be addressed through this API.
    pub fn replace_resource(&mut self, owner: &str, spawns: &[Spawn]) -> anyhow::Result<()> {
        resource::validate_name(owner)?;
        anyhow::ensure!(
            spawns.len() <= wire::MAX_ENTITIES && spawns.iter().all(Spawn::valid),
            "invalid resource population"
        );
        let mut keys = std::collections::BTreeSet::new();
        anyhow::ensure!(
            spawns.iter().all(|spawn| keys.insert(&spawn.key)),
            "duplicate resource population key"
        );
        let prefix = format!("lua/{owner}/");
        let old = {
            let mut query = self
                .db
                .prepare("SELECT id,spawn_key FROM world_entities WHERE substr(spawn_key,1,?)=?")?;
            query
                .query_map(params![i64::try_from(prefix.len())?, prefix], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        anyhow::ensure!(
            self.records.len().saturating_sub(old.len()) + spawns.len() <= wire::MAX_ENTITIES,
            "world entity budget exceeded"
        );
        let desired = spawns
            .iter()
            .map(|spawn| (format!("{prefix}{}", spawn.key), spawn))
            .collect::<BTreeMap<_, _>>();
        let mut removed = Vec::new();
        let mut retained = std::collections::BTreeSet::new();
        for (stored, key) in old {
            let id = u64::try_from(stored)?;
            let record = self
                .records
                .get(&id)
                .ok_or_else(|| anyhow::anyhow!("population entity missing"))?;
            let same = desired.get(&key).is_some_and(|spawn| {
                record.entity.kind == spawn.kind
                    && record.entity.model == spawn.model
                    && record.entity.task == spawn.task
                    && record.entity.driver_model == spawn.driver_model
            });
            if same {
                retained.insert(key);
            } else {
                removed.push(id);
            }
        }
        let now = Instant::now();
        let tx = self.db.transaction()?;
        let mut added = Vec::new();
        for id in &removed {
            tx.execute(
                "DELETE FROM world_entities WHERE id=?",
                [i64::try_from(*id)?],
            )?;
        }
        for (key, spawn) in desired.iter().filter(|(key, _)| !retained.contains(*key)) {
            tx.execute(
                "INSERT INTO world_entities(spawn_key,data) VALUES (?,?)",
                params![key, "{}"],
            )?;
            let id = u64::try_from(tx.last_insert_rowid())?;
            let entity = Entity {
                id,
                kind: spawn.kind,
                model: spawn.model,
                pose: spawn.pose,
                task: spawn.task,
                driver_model: spawn.driver_model,
                owner: None,
                generation: 1,
            };
            tx.execute(
                "UPDATE world_entities SET data=? WHERE id=?",
                params![serde_json::to_string(&entity)?, i64::try_from(id)?],
            )?;
            added.push((
                id,
                Record {
                    entity,
                    sequence: 0,
                    accepted: now,
                    assigned: now,
                    saved: now,
                    dirty: false,
                },
            ));
        }
        tx.commit()?;
        let changed = !removed.is_empty() || !added.is_empty();
        for id in removed {
            self.records.remove(&id);
        }
        self.records.extend(added);
        if spawns.is_empty() {
            self.resource_owners.remove(owner);
        } else {
            self.resource_owners.insert(owner.to_owned());
        }
        if changed {
            self.revision = self.revision.saturating_add(1);
        }
        Ok(())
    }
    pub fn prune_resources(&mut self, active: &[String]) -> anyhow::Result<()> {
        let owners = self
            .resource_owners
            .iter()
            .filter(|owner| !active.contains(owner))
            .cloned()
            .collect::<Vec<_>>();
        for owner in owners {
            if !active.contains(&owner) {
                self.replace_resource(&owner, &[])?;
            }
        }
        Ok(())
    }
    fn flush(&mut self, force: bool, now: Instant) -> anyhow::Result<()> {
        let due = self.records.values().any(|record| {
            record.dirty && (force || now.saturating_duration_since(record.saved) >= SAVE_INTERVAL)
        });
        if !due {
            return Ok(());
        }
        let tx = self.db.transaction()?;
        for (&id, record) in &self.records {
            if record.dirty
                && (force || now.saturating_duration_since(record.saved) >= SAVE_INTERVAL)
            {
                tx.execute(
                    "UPDATE world_entities SET data=? WHERE id=?",
                    params![serde_json::to_string(&record.entity)?, i64::try_from(id)?],
                )?;
            }
        }
        tx.commit()?;
        for record in self.records.values_mut() {
            if record.dirty
                && (force || now.saturating_duration_since(record.saved) >= SAVE_INTERVAL)
            {
                record.saved = now;
                record.dirty = false;
            }
        }
        Ok(())
    }
    fn reconcile(&mut self, players: &[(u64, [f32; 3])], now: Instant) -> Result<(), Error> {
        self.peers.retain(|id, peer| {
            players.iter().any(|(player, _)| player == id)
                && now.saturating_duration_since(peer.seen) < LEASE
        });
        let mut owned = BTreeMap::<u64, usize>::new();
        for record in self.records.values() {
            if let Some(owner) = record.entity.owner {
                *owned.entry(owner).or_default() += 1;
            }
        }
        for record in self.records.values_mut() {
            let entity = &mut record.entity;
            let eligible = |id: u64, position: [f32; 3]| {
                self.peers
                    .get(&id)
                    .is_some_and(|peer| peer.capabilities & wire::capability(entity.kind) != 0)
                    && entity.pose.distance_squared(position) <= wire::INTEREST.powi(2)
            };
            let current = entity.owner.and_then(|id| {
                players
                    .iter()
                    .find(|(player, position)| *player == id && eligible(id, *position))
                    .map(|(_, position)| (id, entity.pose.distance_squared(*position)))
            });
            let expired = now.saturating_duration_since(record.accepted) >= LEASE;
            // Report batches rotate across the owned scene; packet size is not
            // the number of entities a client can simulate and keep visible.
            let candidate = players
                .iter()
                .filter(|(id, position)| {
                    eligible(*id, *position)
                        && (!expired || entity.owner != Some(*id))
                        && (entity.owner == Some(*id)
                            || owned.get(id).copied().unwrap_or(0) < wire::MAX_VISIBLE)
                })
                .map(|(id, position)| (*id, entity.pose.distance_squared(*position)))
                .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
            let next = match (current, candidate) {
                (Some((id, distance)), Some((candidate, next)))
                    if !expired
                        && (candidate == id
                            || now.saturating_duration_since(record.assigned) < LEASE
                            || next + 400.0 >= distance * 0.49) =>
                {
                    Some(id)
                }
                (_, Some((candidate, _))) => Some(candidate),
                (Some((id, _)), None) if !expired => Some(id),
                _ => None,
            };
            if entity.owner != next {
                if let Some(old) = entity.owner {
                    if let Some(count) = owned.get_mut(&old) {
                        *count = count.saturating_sub(1);
                    }
                }
                if let Some(owner) = next {
                    *owned.entry(owner).or_default() += 1;
                }
                entity.owner = next;
                entity.generation = entity.generation.checked_add(1).ok_or(Error::BadFrame)?;
                record.sequence = 0;
                record.accepted = now;
                record.assigned = now;
                record.dirty = true;
                self.revision = self.revision.saturating_add(1);
            }
        }
        Ok(())
    }
    pub fn disconnect(
        &mut self,
        player: u64,
        players: &[(u64, [f32; 3])],
        now: Instant,
    ) -> Result<(), Error> {
        self.peers.remove(&player);
        self.reconcile(players, now)?;
        self.flush(true, now)
            .map_err(|error| Error::Io(std::io::Error::other(error.to_string())))
    }
    pub fn exchange(
        &mut self,
        id: u64,
        update: Update,
        players: &[(u64, [f32; 3])],
        now: Instant,
    ) -> Result<State, Error> {
        if update.reports.len() > wire::MAX_REPORTS
            || update.capabilities & !7 != 0
            || update.reports.iter().any(|report| !report.pose.valid())
        {
            return Err(Error::BadFrame);
        }
        let position = players
            .iter()
            .find(|(player, _)| *player == id)
            .map(|(_, position)| *position)
            .ok_or(Error::BadFrame)?;
        self.peers.insert(
            id,
            Peer {
                capabilities: update.capabilities,
                seen: now,
            },
        );
        self.reconcile(players, now)?;
        for report in update.reports {
            let Some(record) = self.records.get_mut(&report.id) else {
                continue;
            };
            if record.entity.owner != Some(id)
                || record.entity.generation != report.generation
                || report.sequence <= record.sequence
            {
                continue;
            }
            let speed = if record.entity.kind == Kind::Vehicle {
                90.0
            } else {
                12.0
            };
            let elapsed = now
                .saturating_duration_since(record.accepted)
                .as_secs_f32()
                .min(3.0);
            let reach = 2.0 + speed * elapsed;
            if report.pose.distance_squared(record.entity.pose.position) > reach * reach
                || report
                    .pose
                    .velocity
                    .iter()
                    .map(|value| value * value)
                    .sum::<f32>()
                    > speed * speed
            {
                continue;
            }
            record.entity.pose = report.pose;
            record.sequence = report.sequence;
            record.accepted = now;
            record.dirty = true;
            self.revision = self.revision.saturating_add(1);
        }
        self.flush(false, now)
            .map_err(|error| Error::Io(std::io::Error::other(error.to_string())))?;
        let mut visible = self
            .records
            .values()
            .filter(|record| {
                record.entity.pose.distance_squared(position) <= wire::INTEREST.powi(2)
                    || record.entity.owner == Some(id)
            })
            .collect::<Vec<_>>();
        visible.sort_by(|a, b| {
            (a.entity.owner != Some(id))
                .cmp(&(b.entity.owner != Some(id)))
                .then_with(|| {
                    a.entity
                        .pose
                        .distance_squared(position)
                        .total_cmp(&b.entity.pose.distance_squared(position))
                })
                .then(a.entity.id.cmp(&b.entity.id))
        });
        Ok(State {
            world: update.world,
            revision: self.revision,
            entities: visible
                .into_iter()
                .take(wire::MAX_VISIBLE)
                .map(|record| record.entity.clone())
                .collect(),
        })
    }
}
pub(super) fn encode(mut state: State) -> Result<String, Error> {
    loop {
        let bytes = serde_json::to_vec(&state).map_err(|_| Error::BadFrame)?;
        let frame = format!("WORLD {}", resource::encode(&bytes));
        if frame.len() <= romevi_session::FRAME_LIMIT {
            return Ok(frame);
        }
        if state.entities.pop().is_none() {
            return Err(Error::BadFrame);
        }
    }
}
