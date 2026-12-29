// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What server owners and resources can use, as the server itself defines it: the globals of a
//! server script, the console's commands, the settings and their ranges. The API reference
//! (`crates/romevi-api`) is generated from and checked against these, so nothing here is
//! written twice. Nothing else uses them.
use crate::console::REGISTRY;
use romevi_script::{
    CommandSpec,
    surface::{ClassRecord, Global},
};

/// The player slots of a server bound to probe scripts.
const PROBE_CAPACITY: usize = 4;
/// The hosts that check the examples side by side: one a core, this many at most, and this
/// many when the cores are not known.
const MAX_HOSTS: usize = 8;
const DEFAULT_HOSTS: usize = 4;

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
        std::fs::write(
            resource.join(romevi_script::manifest::FILE),
            "scripts = [\"main.lua\"]\n",
        )?;
        std::fs::write(
            resource.join("main.lua"),
            romevi_script::surface::PROBE_SCRIPT,
        )?;
        let server = crate::Server::bind(crate::ServerOptions {
            listen: "127.0.0.1:0".parse()?,
            capacity: PROBE_CAPACITY,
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
/// `scripts = ["server.lua"]`, as the server starts resources (with a world, its entities, storage
/// and database), one after the other: each starts, runs its first tick and stops. For each, none
/// when that went without an error, or the error. The reference's examples are checked so
/// (`crates/romevi-api`).
pub fn start_scripts(scripts: &[String]) -> anyhow::Result<Vec<Option<String>>> {
    let mut random = [0; 8];
    getrandom::fill(&mut random).map_err(|error| anyhow::anyhow!("{error}"))?;
    let root = std::env::temp_dir().join(format!("romevi-examples-{}", u64::from_le_bytes(random)));
    let started = (|| -> anyhow::Result<Vec<Option<String>>> {
        // Several hosts, each with a world and a folder of its own, share the work.
        let hosts = std::thread::available_parallelism()
            .map_or(DEFAULT_HOSTS, |cores| cores.get().min(MAX_HOSTS));
        let size = scripts.len().div_ceil(hosts).max(1);
        let mut chunks = Vec::new();
        for (part, chunk) in scripts.chunks(size).enumerate() {
            let resources = root.join(format!("resources-{part}"));
            let mut names = Vec::with_capacity(chunk.len());
            for (at, script) in chunk.iter().enumerate() {
                let name = format!("example-{}", part * size + at);
                let folder = resources.join(&name);
                std::fs::create_dir_all(&folder)?;
                std::fs::write(
                    folder.join(romevi_script::manifest::FILE),
                    "scripts = [\"server.lua\"]\n",
                )?;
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
                            capacity: PROBE_CAPACITY,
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
    /// The source file of its table, from the repository's root, with `/` between folders.
    pub defined_in: String,
}

/// The console's own commands, as `help` lists them.
pub fn console_commands() -> Vec<ConsoleCommand> {
    REGISTRY
        .commands
        .iter()
        .flat_map(|table| {
            table.commands.iter().map(|command| ConsoleCommand {
                name: command.name,
                aliases: command.aliases,
                group: command.group,
                spec: command.spec(),
                defined_in: table.defined_in.replace('\\', "/"),
            })
        })
        .collect()
}

/// The server's own commands a player may run, when an ACE allows them (`command.<name>`): all of
/// them, through a chat the owner lets pass them on (`console.chat`).
pub fn player_commands() -> Vec<&'static str> {
    let commands = console_commands().into_iter();
    commands.map(|command| command.name).collect()
}

/// Those of them an admin may run by `command` alone; any other needs its own `command.<name>`.
pub fn admin_commands() -> Vec<&'static str> {
    crate::console::OPEN_TO_ADMINS.to_vec()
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

/// Whether a server takes `text` as its file `name` (server.toml, secrets.toml): the reference
/// and the guides check every example they show so (`crates/romevi-api`).
pub fn check_config(name: &str, text: &str) -> Result<(), crate::config::Problems> {
    crate::config::Settings::check_text(name, text, &REGISTRY).map(drop)
}

/// Whether the set-up takes `text` as a template's template.toml.
pub fn check_template(text: &str) -> Result<(), String> {
    let about = crate::panel::template::About::read(text);
    about.map(drop).map_err(|refusal| refusal.message)
}

/// The most entities the server keeps, all resources and players together.
pub const MAX_ENTITIES: usize = crate::world::entities::MAX_ENTITIES;

/// What every server starts with: the ACEs no file needs to give.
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
    use super::*;

    #[test]
    fn an_example_is_checked_as_the_server_would_read_it() {
        let level = crate::log::level();
        let server = |text: &str| check_config("server.toml", text);
        assert!(server("[server]\nmax_players = 1").is_ok());
        assert!(server("[server]\nmax_players = 2049").is_err());
        assert!(server("include = [\"not-here.toml\"]").is_ok());
        assert!(server("[server]\nverbosity = \"debug\"").is_ok());
        assert_eq!(crate::log::level(), level, "the log keeps its level");
        let key = "[server]\nlicense_key = \"romevi_sk_example\"";
        assert!(server(key).is_err());
        assert!(check_config("secrets.toml", key).is_ok());
    }
}
