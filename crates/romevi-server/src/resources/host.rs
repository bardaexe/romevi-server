use super::{
    catalog::{self, Bundle},
    storage,
};
use romevi_script::{Outbound, Runtime, ScriptPlayer, Side};
use romevi_session::{
    Error, FRAME_LIMIT,
    resource::{self, Event},
};
use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
    time::{Duration, Instant},
};

/// To a player: the answer to their command, as text.
const COMMAND_REPLY: &str = "romevi:commandReply";
/// To a player: a resource moved them to `[x, y, z]`.
const TELEPORT: &str = "romevi:teleport";
const NOT_PERMITTED: &str = "Command unavailable or not permitted.";

pub(super) struct Host {
    world: Option<std::sync::Weak<crate::Shared>>,
    entries: super::entry::Entries,
    connections: BTreeMap<u64, u64>,
    actions: Vec<WorldAction>,
    pub runtime: Runtime,
    pub bundles: Vec<Bundle>,
    pub queues: BTreeMap<u64, VecDeque<Event>>,
    players: BTreeMap<u64, ScriptPlayer>,
    rates: BTreeMap<u64, VecDeque<Instant>>,
    root: PathBuf,
    starts: Vec<String>,
    assets: catalog::Assets,
    /// Resources that did not load or start, and why. They are left out; everything else runs.
    pub failed: Vec<(String, String)>,
}

impl Drop for Host {
    fn drop(&mut self) {
        if let Some(shared) = self.world.as_ref().and_then(std::sync::Weak::upgrade) {
            if let Some(world) = shared.world.get() {
                if let Err(error) = world.prune_resources(&[]) {
                    eprintln!("Resource population shutdown failed: {error:#}");
                }
            }
        }
    }
}

pub(super) enum WorldAction {
    Moderate(crate::moderation::Command),
    Enter {
        player: u64,
        connection: u64,
        prepared: super::entry::Prepared,
    },
    /// Hide the player until a resource spawns them (again).
    Despawn(u64),
    Teleport(u64, [f32; 3]),
}

impl Host {
    #[cfg(test)]
    pub fn with_starts(
        root: PathBuf,
        database: PathBuf,
        starts: Vec<String>,
    ) -> anyhow::Result<Self> {
        Self::with_world(root, database, starts, None)
    }
    #[cfg(test)]
    pub fn with_world(
        root: PathBuf,
        database: PathBuf,
        starts: Vec<String>,
        world: Option<std::sync::Weak<crate::Shared>>,
    ) -> anyhow::Result<Self> {
        Self::with_assets(root, database, starts, catalog::Assets::new(), world)
    }
    pub fn with_assets(
        root: PathBuf,
        database: PathBuf,
        starts: Vec<String>,
        assets: catalog::Assets,
        world: Option<std::sync::Weak<crate::Shared>>,
    ) -> anyhow::Result<Self> {
        let loaded = catalog::load_with_assets(&root, &starts, &assets);
        let mut runtime = Runtime::new(Side::Server);
        storage::install_with_world(&mut runtime, storage::open(&database)?, world.clone());
        let mut host = Self {
            world,
            entries: Default::default(),
            connections: BTreeMap::new(),
            actions: Vec::new(),
            runtime,
            bundles: Vec::new(),
            queues: BTreeMap::new(),
            players: BTreeMap::new(),
            rates: BTreeMap::new(),
            root,
            starts,
            assets,
            failed: Vec::new(),
        };
        host.start_loaded(loaded);
        if let Some(shared) = host.world.as_ref().and_then(std::sync::Weak::upgrade) {
            if let Some(world) = shared.world.get() {
                world.prune_resources(
                    &host
                        .bundles
                        .iter()
                        .map(|bundle| bundle.client.info.name.clone())
                        .collect::<Vec<_>>(),
                )?;
            }
        }
        host.prune_population()?;
        Ok(host)
    }
    /// Start what loaded, dependencies first. A resource that fails to start, or whose
    /// dependency did, is flagged and left out; the others start regardless.
    fn start_loaded(&mut self, loaded: catalog::Loaded) {
        self.failed = loaded.failed;
        for bundle in loaded.bundles {
            let name = bundle.client.info.name.clone();
            let started = match bundle
                .manifest
                .dependencies
                .iter()
                .find(|d| !self.runtime.names().contains(*d))
            {
                Some(dependency) => Err(format!("its dependency {dependency} did not start")),
                None => self
                    .runtime
                    .start(&bundle.scripts, None)
                    .map_err(|error| error.to_string()),
            };
            match started {
                Ok(()) => self.bundles.push(bundle),
                Err(reason) => self.failed.push((name, reason)),
            }
        }
        for (name, reason) in &self.failed {
            eprintln!("Resource {name} is not running: {reason}");
        }
    }
    fn prune_population(&self) -> anyhow::Result<()> {
        if let Some(shared) = self.world.as_ref().and_then(std::sync::Weak::upgrade) {
            if let Some(world) = shared.world.get() {
                world.prune_resources(&self.runtime.names())?;
            }
        }
        Ok(())
    }

    pub fn players(&mut self, players: Vec<ScriptPlayer>) {
        self.runtime.set_players(&players);
        let next: BTreeMap<_, _> = players.into_iter().map(|p| (p.id, p)).collect();
        for id in self.players.keys().filter(|id| !next.contains_key(id)) {
            self.runtime.lifecycle(
                &Event {
                    name: "playerDropped".into(),
                    args: vec![serde_json::json!("disconnected")],
                },
                *id,
            );
            self.queues.remove(id);
            self.rates.remove(id);
            self.entries.remove(*id);
            self.connections.remove(id);
        }
        for id in next.keys().filter(|id| !self.players.contains_key(id)) {
            self.queues.entry(*id).or_default();
            self.runtime.lifecycle(
                &Event {
                    name: "playerJoining".into(),
                    args: Vec::new(),
                },
                *id,
            );
        }
        self.players = next;
    }

    pub fn connection(&mut self, source: u64, connection: u64) {
        if self
            .connections
            .insert(source, connection)
            .is_some_and(|previous| previous != connection)
        {
            self.entries.remove(source);
            self.queues.entry(source).or_default().clear();
            self.rates.remove(&source);
            self.runtime.lifecycle(
                &Event {
                    name: "playerDropped".into(),
                    args: vec![serde_json::json!("reconnected")],
                },
                source,
            );
            self.runtime.lifecycle(
                &Event {
                    name: "playerJoining".into(),
                    args: Vec::new(),
                },
                source,
            );
        }
    }
    pub fn entered(&mut self, source: u64, prepared: &super::entry::Prepared) {
        if let Some(event) = self.entries.confirm(source, prepared) {
            self.runtime.lifecycle(&event, source);
            if let Some(queue) = self.queues.get_mut(&source) {
                if queue.len() == resource::MAX_PENDING {
                    queue.pop_front();
                }
                queue.push_back(event);
            }
        }
    }

    pub fn frame(&mut self, source: u64, frame: &str) -> Result<String, Error> {
        let mut fields = frame.split_whitespace();
        match fields.next() {
            Some("RESOURCES") if fields.next().is_none() => {
                let active = self.runtime.names();
                let running: Vec<_> = self
                    .bundles
                    .iter()
                    .filter(|b| active.contains(&b.client.info.name))
                    .collect();
                let mut frame = format!("RESOURCES {}", running.len());
                for bundle in running {
                    frame.push_str(&format!(
                        " {}:{}",
                        bundle.client.info.name, bundle.client.info.version_hash
                    ));
                }
                if frame.len() > FRAME_LIMIT {
                    return Err(Error::Resource);
                }
                Ok(frame)
            }
            Some("FILES") => {
                let name = fields.next().ok_or(Error::BadFrame)?;
                if fields.next().is_some() {
                    return Err(Error::BadFrame);
                }
                Ok(catalog::file_frame(&self.bundle(name)?.client))
            }
            Some("FETCH") => {
                let name = fields.next().ok_or(Error::BadFrame)?;
                let path = fields.next().ok_or(Error::BadFrame)?;
                let offset: usize = romevi_session::parse_field(fields.next())?;
                resource::validate_path(path)?;
                if fields.next().is_some() {
                    return Err(Error::BadFrame);
                }
                let bytes = self
                    .bundle(name)?
                    .client
                    .files
                    .get(path)
                    .ok_or(Error::Resource)?;
                if offset > bytes.len() {
                    return Err(Error::BadFrame);
                }
                let chunk = &bytes[offset..bytes.len().min(offset + resource::CHUNK_SIZE)];
                Ok(format!(
                    "CHUNK {offset} {} {}",
                    bytes.len(),
                    if chunk.is_empty() {
                        "-".into()
                    } else {
                        resource::encode(chunk)
                    }
                ))
            }
            Some("EVENT") => {
                let name = fields.next().ok_or(Error::BadFrame)?;
                let payload = fields.next().ok_or(Error::BadFrame)?;
                let event = Event::from_request(name, payload)?;
                if fields.next().is_some() || !self.players.contains_key(&source) {
                    return Err(Error::BadFrame);
                }
                let now = Instant::now();
                let rate = self.rates.entry(source).or_default();
                while rate
                    .front()
                    .is_some_and(|at| now.duration_since(*at) >= Duration::from_secs(1))
                {
                    rate.pop_front();
                }
                if rate.len() >= resource::MAX_EVENTS_PER_SECOND {
                    return Err(Error::Rate);
                }
                rate.push_back(now);
                if event.name == romevi_script::COMMAND_EVENT {
                    let [serde_json::Value::String(command)] = event.args.as_slice() else {
                        return Err(Error::BadFrame);
                    };
                    if command.len() > 1024
                        || !command.starts_with('/')
                        || command.chars().any(char::is_control)
                    {
                        return Err(Error::BadFrame);
                    }
                    let authorized = self.players.get(&source).is_some_and(|player| player.admin);
                    if let Some(result) =
                        crate::moderation::parse(command, source, &self.connections)
                    {
                        if !authorized {
                            self.reply(source, NOT_PERMITTED);
                        } else {
                            match result {
                                Ok(command) => self.actions.push(WorldAction::Moderate(command)),
                                Err(error) => self.reply(source, error),
                            }
                        }
                        return Ok("OK".into());
                    }
                    if let Err(error) = self.runtime.command(source, command, authorized) {
                        eprintln!("Player command refused: {error}");
                        self.reply(source, NOT_PERMITTED);
                    }
                    return Ok("OK".into());
                }
                if event.name == super::entry::SPAWNED {
                    let prepared = self
                        .entries
                        .acknowledgement(source, &event.args, now)
                        .ok_or(Error::Resource)?;
                    self.actions.push(WorldAction::Enter {
                        player: source,
                        connection: self.connections.get(&source).copied().unwrap_or(0),
                        prepared,
                    });
                    return Ok("OK".into());
                }
                self.runtime.dispatch(&event, Some(source));
                Ok("OK".into())
            }
            _ => Err(Error::BadFrame),
        }
    }

    fn bundle(&self, name: &str) -> Result<&Bundle, Error> {
        resource::validate_name(name)?;
        if !self.runtime.names().iter().any(|n| n == name) {
            return Err(Error::Resource);
        }
        self.bundles
            .iter()
            .find(|b| b.client.info.name == name)
            .ok_or(Error::Resource)
    }

    pub fn append(&mut self, source: u64, mut frame: String) -> Result<String, Error> {
        if let Some(queue) = self.queues.get_mut(&source) {
            let existing = frame
                .split_whitespace()
                .filter(|token| token.starts_with('~'))
                .count();
            for _ in 0..resource::MAX_EVENTS_PER_STATE.saturating_sub(existing) {
                let Some(event) = queue.front() else {
                    break;
                };
                let token = event.token()?;
                if frame.len() + token.len() + 2 > FRAME_LIMIT {
                    break;
                }
                frame.push_str(" ~");
                frame.push_str(&token);
                queue.pop_front();
            }
        }
        Ok(frame)
    }

    pub fn outgoing(&mut self) -> Vec<WorldAction> {
        let mut drops = std::mem::take(&mut self.actions);
        // Bound local event chains as well as network event queues.
        for _ in 0..16 {
            let events = self.runtime.drain();
            if events.is_empty() {
                break;
            }
            for event in events {
                match event {
                    Outbound::Local(event) => self.runtime.dispatch(&event, None),
                    Outbound::Client { target, event } => {
                        for (id, queue) in &mut self.queues {
                            if target == -1 || u64::try_from(target).ok() == Some(*id) {
                                if queue.len() == resource::MAX_PENDING {
                                    queue.pop_front();
                                    eprintln!("Script event queue overflow: player={id}");
                                }
                                queue.push_back(event.clone());
                            }
                        }
                    }
                    Outbound::Drop { player, reason } => {
                        if let Some(connection) = self
                            .connections
                            .get(&player)
                            .copied()
                            .filter(|connection| *connection != 0)
                        {
                            if let Some(reason) =
                                crate::accounts::moderation::Reason::parse(if reason.is_empty() {
                                    "Removed by a server resource."
                                } else {
                                    &reason
                                })
                            {
                                drops.push(WorldAction::Moderate(crate::moderation::Command {
                                    source: 0,
                                    connection: 0,
                                    action: crate::moderation::Action::Remove {
                                        target: player,
                                        connection,
                                        removal: crate::moderation::Removal::Kick,
                                        reason,
                                    },
                                }));
                            } else {
                                eprintln!(
                                    "Resource attempted a player removal with an invalid reason"
                                );
                            }
                        }
                    }
                    Outbound::Teleport { player, coords } => {
                        if let Some(queue) = self.queues.get_mut(&player) {
                            if queue.len() == resource::MAX_PENDING {
                                queue.pop_front();
                                eprintln!("Script event queue overflow: player={player}");
                            }
                            queue.push_back(Event {
                                name: TELEPORT.into(),
                                args: vec![serde_json::json!(coords)],
                            });
                            drops.push(WorldAction::Teleport(player, coords));
                        }
                    }
                    Outbound::Spawn {
                        player,
                        position,
                        heading,
                    } => {
                        drops.push(WorldAction::Despawn(player));
                        let Some(spawn) = super::entry::pose(position, heading) else {
                            eprintln!("Spawn refused: player={player} is not placed on the map");
                            continue;
                        };
                        if !self.queues.contains_key(&player) {
                            continue;
                        }
                        match self.entries.prepare(player, spawn, Instant::now()) {
                            Ok(event) => {
                                if let Some(queue) = self.queues.get_mut(&player) {
                                    if queue.len() == resource::MAX_PENDING {
                                        queue.pop_front();
                                    }
                                    queue.push_back(event);
                                }
                            }
                            Err(error) => eprintln!("Spawn refused: {}", error.code()),
                        }
                    }
                    Outbound::Despawn { player } => {
                        self.entries.remove(player);
                        drops.push(WorldAction::Despawn(player));
                    }
                    Outbound::Server(_) => {}
                    Outbound::Log { resource, message } => eprintln!("[Lua {resource}] {message}"),
                }
            }
        }
        for error in self.runtime.errors.drain(..) {
            eprintln!("Script callback failed: {error}");
        }
        if let Err(error) = self.prune_population() {
            eprintln!("Resource population cleanup failed: {error:#}");
        }
        drops
    }

    pub fn console(&mut self, line: &str) -> anyhow::Result<()> {
        if let Some(command) = crate::moderation::parse(line, 0, &self.connections) {
            self.actions
                .push(WorldAction::Moderate(command.map_err(anyhow::Error::msg)?));
            return Ok(());
        }
        let words: Vec<_> = line.split_whitespace().collect();
        match words.as_slice() {
            ["stop", name] => {
                if self.bundles.iter().any(|b| {
                    self.runtime.names().contains(&b.client.info.name)
                        && b.manifest.dependencies.iter().any(|d| d == name)
                }) {
                    anyhow::bail!("resource has running dependants");
                }
                self.runtime.stop(name)?;
                self.prune_population()?;
            }
            ["start", name] => {
                for bundle in &self.bundles {
                    if bundle.client.info.name == *name {
                        if bundle
                            .manifest
                            .dependencies
                            .iter()
                            .any(|d| !self.runtime.names().contains(d))
                        {
                            anyhow::bail!("start dependencies first");
                        }
                        self.runtime.start(&bundle.scripts, None)?;
                        self.runtime
                            .set_players(&self.players.values().cloned().collect::<Vec<_>>());
                        return Ok(());
                    }
                }
                anyhow::bail!("unknown resource");
            }
            ["refresh"] | ["restart", _] => {
                let loaded = catalog::load_with_assets(&self.root, &self.starts, &self.assets);
                for bundle in std::mem::take(&mut self.bundles).iter().rev() {
                    self.runtime.stop(&bundle.client.info.name)?;
                }
                self.start_loaded(loaded);
                let players = self.players.values().cloned().collect();
                self.players.clear();
                self.players(players);
            }
            _ => {
                self.runtime.command(0, line, true)?;
            }
        }
        Ok(())
    }

    /// The answer to a player's command (the server console prints it). A resource shows it.
    pub(super) fn reply(&mut self, player: u64, text: &str) {
        if player == 0 {
            eprintln!("{text}");
            return;
        }
        if let Some(queue) = self.queues.get_mut(&player) {
            if queue.len() == resource::MAX_PENDING {
                queue.pop_front();
            }
            queue.push_back(Event {
                name: COMMAND_REPLY.into(),
                args: vec![serde_json::json!(text)],
            });
        }
    }
}
