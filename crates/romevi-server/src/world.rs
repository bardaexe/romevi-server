use romevi_session::{Error, resource::Event};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    path::Path,
    sync::Mutex,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
mod entities;
#[cfg(test)]
mod transport_tests;
pub(crate) struct Service {
    id: String,
    anchor: u64,
    start: u32,
    weather: u32,
    entities: Mutex<entities::Store>,
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}
impl Service {
    pub fn open(path: &Path, weather: Option<u32>) -> anyhow::Result<Self> {
        let mut db = Connection::open(path)?;
        db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE IF NOT EXISTS world_metadata (key TEXT PRIMARY KEY,value TEXT NOT NULL);")?;
        let tx = db.transaction()?;
        let id: Option<String> = tx
            .query_row(
                "SELECT value FROM world_metadata WHERE key='id'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        if id.is_none() {
            let mut random = [0; 16];
            getrandom::fill(&mut random)
                .map_err(|error| anyhow::anyhow!("world identifier: {error}"))?;
            let id: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
            for (key, value) in [
                ("id", id),
                ("anchor", now().to_string()),
                ("start", "43200".into()),
                ("weather", "0".into()),
            ] {
                tx.execute(
                    "INSERT INTO world_metadata(key,value) VALUES (?,?)",
                    params![key, value],
                )?;
            }
        }
        if let Some(weather) = weather {
            tx.execute(
                "UPDATE world_metadata SET value=? WHERE key='weather'",
                [weather.to_string()],
            )?;
        }
        let read = |key: &str| -> rusqlite::Result<String> {
            tx.query_row(
                "SELECT value FROM world_metadata WHERE key=?",
                [key],
                |row| row.get(0),
            )
        };
        let id = read("id")?;
        let anchor = read("anchor")?.parse()?;
        let start = read("start")?.parse()?;
        let weather = read("weather")?.parse()?;
        anyhow::ensure!(
            id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()) && start < 86400,
            "invalid stored world metadata"
        );
        tx.commit()?;
        Ok(Self {
            id,
            anchor,
            start,
            weather,
            entities: Mutex::new(entities::Store::open(path)?),
        })
    }
    fn seconds_at(&self, wall: u64) -> u32 {
        let elapsed = wall.saturating_sub(self.anchor) % 86400;
        u32::try_from((u64::from(self.start) + elapsed * 30) % 86400).unwrap_or(0)
    }
    pub fn population(&self, path: &Path) -> anyhow::Result<()> {
        anyhow::ensure!(
            std::fs::metadata(path)?.len() <= 256 * 1024,
            "population catalog exceeds 256 KiB"
        );
        let spawns: Vec<romevi_session::shared_world::entities::Spawn> =
            serde_json::from_slice(&std::fs::read(path)?)?;
        self.entities
            .lock()
            .map_err(|_| anyhow::anyhow!("world store poisoned"))?
            .seed(&spawns)
    }
    pub fn exchange(
        &self,
        id: u64,
        payload: &str,
        players: &[(u64, [f32; 3])],
    ) -> Result<String, Error> {
        let update: romevi_session::shared_world::entities::Update =
            serde_json::from_slice(&romevi_session::resource::decode(payload)?)
                .map_err(|_| Error::BadFrame)?;
        if update.world != self.id {
            return Err(Error::BadFrame);
        }
        let state = self
            .entities
            .lock()
            .map_err(|_| Error::BadFrame)?
            .exchange(id, update, players, Instant::now())?;
        entities::encode(state)
    }
    pub fn resource_population(
        &self,
        owner: &str,
        spawns: &[romevi_session::shared_world::entities::Spawn],
    ) -> anyhow::Result<()> {
        self.entities
            .lock()
            .map_err(|_| anyhow::anyhow!("world store poisoned"))?
            .replace_resource(owner, spawns)
    }
    pub fn prune_resources(&self, active: &[String]) -> anyhow::Result<()> {
        self.entities
            .lock()
            .map_err(|_| anyhow::anyhow!("world store poisoned"))?
            .prune_resources(active)
    }
    pub fn disconnect(&self, id: u64, players: &[(u64, [f32; 3])]) {
        if let Err(error) = self
            .entities
            .lock()
            .map_err(|_| Error::BadFrame)
            .and_then(|mut store| store.disconnect(id, players, Instant::now()))
        {
            warn!(
                "server",
                "saving a player's place in the world failed: {error}"
            );
        }
    }
    pub fn append(&self, frame: &mut String) -> Result<(), Error> {
        let wall = now();
        let state = serde_json::json!({"schema":1,"id":self.id,"seconds":self.seconds_at(wall),"weather":self.weather,"revision":wall});
        let token = Event::new("romevi:world", vec![state])?.token()?;
        if frame.len() + token.len() + 2 > romevi_session::FRAME_LIMIT {
            return Err(Error::BadFrame);
        }
        frame.push_str(" ~");
        frame.push_str(&token);
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clock_advances_from_server_anchor_and_wraps_at_midnight() {
        let mut service = Service::open(Path::new(":memory:"), None).unwrap();
        service.anchor = 100;
        service.start = 86390;
        assert_eq!(service.seconds_at(101), 20);
        assert_eq!(service.seconds_at(99), 86390);
    }
    #[test]
    fn independent_world_identity_survives_restart() {
        let mut random = [0; 8];
        getrandom::fill(&mut random).unwrap();
        let path = std::env::temp_dir().join(format!(
            "romevi-world-{}.sqlite",
            u64::from_le_bytes(random)
        ));
        let first = Service::open(&path, Some(12)).unwrap();
        let second = Service::open(&path, None).unwrap();
        assert_eq!(first.id, second.id);
        assert_eq!(second.weather, 12);
        drop(first);
        drop(second);
        std::fs::remove_file(path).unwrap();
    }
}
