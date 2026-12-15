// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What server owners and resources can use, as the server itself defines it: the globals of a
//! server script, the console's commands, the settings and their ranges. The API reference
//! (`crates/romevi-api`) is generated from and checked against these, so nothing here is
//! written twice. Nothing else uses them.
use romevi_script::{
    CommandSpec,
    surface::{ClassRecord, Global},
};

/// What a server script sees, with the server's entity, storage and database functions: the
/// globals of a resource started as the server starts its resources, on a world of its own, and
/// the classes of the API as the runtime's class helper recorded them.
pub fn script_surface() -> anyhow::Result<(Vec<Global>, Vec<ClassRecord>)> {
    let mut random = [0; 8];
    getrandom::fill(&mut random).map_err(|error| anyhow::anyhow!("{error}"))?;
    let root = std::env::temp_dir().join(format!("romevi-surface-{}", u64::from_le_bytes(random)));
    let resource = root.join("resources").join(romevi_script::surface::PROBE);
    std::fs::create_dir_all(&resource)?;
    let listed = (|| {
        std::fs::write(resource.join("manifest.lua"), "script 'main.lua'\n")?;
        std::fs::write(
            resource.join("main.lua"),
            romevi_script::surface::PROBE_SCRIPT,
        )?;
        let server = crate::Server::bind(crate::ServerOptions {
            listen: "127.0.0.1:0".parse()?,
            capacity: 4,
            key: String::new(),
        })?;
        crate::resources::surface(
            root.join("resources"),
            root.join("framework.sqlite"),
            std::sync::Arc::downgrade(&server.shared),
        )
    })();
    std::fs::remove_dir_all(&root)?;
    listed
}

/// Start each script of `scripts` as a resource of its own, whose manifest is
/// `script 'server.lua'`, as the server starts resources (with a world, its entities, storage
/// and database), one after the other: each starts, runs its first tick and stops. For each, none
/// when that went without an error, or the error. The reference's examples are checked so
/// (`crates/romevi-api`).
pub fn start_scripts(scripts: &[String]) -> anyhow::Result<Vec<Option<String>>> {
    let mut random = [0; 8];
    getrandom::fill(&mut random).map_err(|error| anyhow::anyhow!("{error}"))?;
    let root = std::env::temp_dir().join(format!("romevi-examples-{}", u64::from_le_bytes(random)));
    let started = (|| -> anyhow::Result<Vec<Option<String>>> {
        // Several hosts, each with a world and a folder of its own, share the work.
        let hosts = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
        let size = scripts.len().div_ceil(hosts).max(1);
        let mut chunks = Vec::new();
        for (part, chunk) in scripts.chunks(size).enumerate() {
            let resources = root.join(format!("resources-{part}"));
            let mut names = Vec::with_capacity(chunk.len());
            for (at, script) in chunk.iter().enumerate() {
                let name = format!("example-{}", part * size + at);
                let folder = resources.join(&name);
                std::fs::create_dir_all(&folder)?;
                std::fs::write(folder.join("manifest.lua"), "script 'server.lua'\n")?;
                std::fs::write(folder.join("server.lua"), script)?;
                names.push(name);
            }
            chunks.push((
                resources,
                root.join(format!("framework-{part}.sqlite")),
                names,
            ));
        }
        std::thread::scope(|scope| {
            let workers: Vec<_> = chunks
                .into_iter()
                .map(|(resources, database, names)| {
                    scope.spawn(move || {
                        let server = crate::Server::bind(crate::ServerOptions {
                            listen: "127.0.0.1:0".parse()?,
                            capacity: 4,
                            key: String::new(),
                        })?;
                        crate::resources::try_resources(
                            resources,
                            database,
                            std::sync::Arc::downgrade(&server.shared),
                            &names,
                        )
                    })
                })
                .collect();
            let mut results = Vec::with_capacity(scripts.len());
            for worker in workers {
                let started = worker
                    .join()
                    .map_err(|_| anyhow::anyhow!("a host starting examples panicked"))??;
                results.extend(started);
            }
            Ok(results)
        })
    })();
    let _ = std::fs::remove_dir_all(&root);
    started
}

/// One of the console's own commands.
pub struct ConsoleCommand {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    /// Where `help` lists it: Server, Players, Permissions, Resources, Settings.
    pub group: &'static str,
    pub spec: CommandSpec,
}

/// The console's own commands, as `help` lists them.
pub fn console_commands() -> Vec<ConsoleCommand> {
    crate::console::builtins()
        .iter()
        .map(|command| ConsoleCommand {
            name: command.name,
            aliases: command.aliases,
            group: command.group,
            spec: command.spec.clone(),
        })
        .collect()
}

/// The server's own commands a player may run, when an ACE allows them (`command.<name>`);
/// the rest are the console's and resources'.
pub fn player_commands() -> Vec<&'static str> {
    let mut commands = crate::moderation::PLAYER_COMMANDS.to_vec();
    commands.push("money");
    commands
}

/// Settings server.cfg holds that the console's `set` refuses: they change with a restart.
pub fn restart_settings() -> Vec<&'static str> {
    crate::console::RESTART_SETTINGS.to_vec()
}

/// server.cfg lines that `exec` on the console refuses: read when the server starts only.
pub fn start_only() -> Vec<&'static str> {
    crate::console::START_ONLY.to_vec()
}

/// What a shared-world setting takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Takes {
    /// A number in this range, decimals allowed; the unit, if any (` seconds`).
    Number(f64, f64, &'static str),
    /// A whole number in this range.
    Whole(u64, u64, &'static str),
    /// `on` or `off` (also `1`/`0`, `true`/`false`, `yes`/`no`).
    Switch,
}

/// The shared world's settings (`set <name> <value>`, server.cfg or the console), in order.
pub fn world_settings() -> Vec<(&'static str, Takes)> {
    use crate::config::Takes as T;
    crate::config::WORLD_SETTINGS
        .iter()
        .map(|(name, takes)| {
            (
                *name,
                match *takes {
                    T::Number(low, high, unit) => Takes::Number(low, high, unit),
                    T::Whole(low, high, unit) => Takes::Whole(low, high, unit),
                    T::Switch => Takes::Switch,
                },
            )
        })
        .collect()
}

/// The log's levels, lowest first, with what each adds.
pub fn log_levels() -> Vec<(&'static str, &'static str)> {
    crate::log::Level::ALL
        .iter()
        .map(|level| (level.name(), level.describe()))
        .collect()
}

/// The log's topics, with what each covers.
pub fn log_topics() -> Vec<(&'static str, &'static str)> {
    crate::log::TOPICS.to_vec()
}

/// What server.cfg says to `line`: `Ok` when the server would start with it, or why not. A
/// line is read as it would be in a server.cfg of its own.
pub fn check_config_line(line: &str) -> anyhow::Result<()> {
    let mut random = [0; 8];
    getrandom::fill(&mut random).map_err(|error| anyhow::anyhow!("{error}"))?;
    let root = std::env::temp_dir().join(format!("romevi-surface-{}", u64::from_le_bytes(random)));
    std::fs::create_dir_all(&root)?;
    // `set verbosity` sets the log's level as it is read: put it back.
    let level = crate::log::level();
    let loaded = std::fs::write(root.join("server.cfg"), format!("{line}\n"))
        .map_err(anyhow::Error::from)
        .and_then(|()| crate::config::Settings::load(&root.join("server.cfg")).map(drop));
    crate::log::set_level(level);
    std::fs::remove_dir_all(&root)?;
    loaded
}

/// The most entities the server keeps, all resources and players together.
pub const MAX_ENTITIES: usize = crate::entities::MAX_ENTITIES;

/// What a shared-world setting is when nothing sets it, as the server reads it.
pub fn world_setting_default(name: &str) -> Option<String> {
    let world = crate::world::Settings::from_convars(&Default::default());
    let money = crate::money::Settings::from_convars(&Default::default());
    let seconds = |duration: std::time::Duration| duration.as_secs().to_string();
    Some(match name {
        "population_crowd" => world.crowd.to_string(),
        "population_traffic" => world.traffic.to_string(),
        "telemetry" => if world.telemetry { "on" } else { "off" }.to_owned(),
        "hit_rewind_ms" => crate::fights::DEFAULT_REWIND_MS.to_string(),
        "vehicle_abandon_seconds" => seconds(crate::entities::DEFAULT_ABANDON),
        "ped_dead_remove_seconds" => seconds(crate::entities::DEFAULT_DEAD),
        "routing_bucket_idle_seconds" => seconds(crate::buckets::DEFAULT_IDLE),
        "resource_entity_limit" => crate::entities::DEFAULT_RESOURCE_LIMIT.to_string(),
        "resource_ped_limit" => crate::entities::DEFAULT_RESOURCE_PEDS.to_string(),
        "street_cell_peds" => crate::streets::DEFAULT_CELL_PEDS.to_string(),
        "street_cell_vehicles" => crate::streets::DEFAULT_CELL_VEHICLES.to_string(),
        "street_player_peds" => crate::streets::DEFAULT_PLAYER_PEDS.to_string(),
        "street_player_vehicles" => crate::streets::DEFAULT_PLAYER_VEHICLES.to_string(),
        "interaction_limit" => crate::ui::DEFAULT_LIMIT.to_string(),
        "interaction_resource_limit" => crate::ui::DEFAULT_RESOURCE_LIMIT.to_string(),
        "money_start_cash" => money.start.cash.to_string(),
        "money_start_bank" => money.start.bank.to_string(),
        "money_from_game" => if money.from_game { "on" } else { "off" }.to_owned(),
        _ => return crate::features::default_of(name),
    })
}

/// What every server starts with: `add_ace` lines no file needs.
pub fn default_aces() -> Vec<(String, String, bool)> {
    romevi_script::ace::Permissions::default()
        .aces()
        .map(|ace| (ace.principal.clone(), ace.object.clone(), ace.allow))
        .collect()
}

/// The protocol this server speaks (`romevi_session::VERSION`).
pub const PROTOCOL: &str = romevi_session::VERSION;
/// The most player slots `sv_maxclients` takes.
pub const PLAYER_CEILING: usize = romevi_session::PLAYER_CEILING;

#[cfg(test)]
mod tests {
    #[test]
    fn every_world_setting_has_a_default() {
        for (name, _) in super::world_settings() {
            assert!(super::world_setting_default(name).is_some(), "{name}");
        }
    }
}
