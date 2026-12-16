// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What server owners and resources can use, as the server itself defines it: the globals of a
//! server script, the console's commands, the settings and their ranges. The API reference
//! (`crates/romevi-api`) is generated from and checked against these, so nothing here is
//! written twice. Nothing else uses them.
use crate::{config::When, console::REGISTRY};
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
        std::fs::write(resource.join("manifest.lua"), "script 'main.lua'\n")?;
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
            table
                .commands
                .iter()
                .filter(|command| command.when != When::Start)
                .map(|command| ConsoleCommand {
                    name: command.name,
                    aliases: command.aliases,
                    group: command.group,
                    spec: command.spec(),
                    defined_in: table.defined_in.replace('\\', "/"),
                })
        })
        .collect()
}

/// The server's own commands a player may run, when an ACE allows them (`command.<name>`);
/// the rest are the console's and resources'.
pub fn player_commands() -> Vec<&'static str> {
    let mut commands = crate::identity::moderation::PLAYER_COMMANDS.to_vec();
    commands.push("money");
    commands
}

/// The commands and settings server.cfg holds that the console's `set` and `exec` refuse:
/// they are read when the server starts.
pub fn restart_settings() -> Vec<&'static str> {
    let commands = REGISTRY
        .commands()
        .filter(|command| command.when == When::Start);
    let settings = REGISTRY
        .settings()
        .filter(|setting| setting.when == When::Start);
    commands
        .map(|command| command.name)
        .chain(settings.map(|setting| setting.name))
        .collect()
}

/// server.cfg lines that `exec` on the console refuses: read when the server starts only.
pub fn start_only() -> Vec<&'static str> {
    REGISTRY
        .commands()
        .filter(|command| command.when == When::Start)
        .map(|command| command.name)
        .collect()
}

/// The first words server.cfg reads (`sv_maxclients`, `set`...), the retired ones included.
pub fn directives() -> Vec<&'static str> {
    let read = REGISTRY
        .commands()
        .filter(|command| command.when != When::Console);
    read.map(|command| command.name)
        .chain(
            crate::config::retired::COMMANDS
                .iter()
                .map(|retired| retired.name),
        )
        .collect()
}

/// The names `set` treats as the server's own besides the shared world's: those the server
/// keeps itself, and the retired ones.
pub fn server_settings() -> Vec<&'static str> {
    let kept = REGISTRY.settings().filter(|setting| !setting.variable);
    kept.map(|setting| setting.name)
        .chain(
            crate::config::retired::SETTINGS
                .iter()
                .map(|retired| retired.name),
        )
        .collect()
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
    /// Text.
    Text,
}

/// The shared world's settings (`set <name> <value>`, server.cfg or the console), in order:
/// the settings kept with the variables.
pub fn world_settings() -> Vec<(&'static str, Takes)> {
    use crate::config::Takes as T;
    REGISTRY
        .settings()
        .filter(|setting| setting.variable)
        .map(|setting| {
            (
                setting.name,
                match setting.takes {
                    T::Number(low, high, unit) => Takes::Number(low, high, unit),
                    T::Whole(low, high, unit) => Takes::Whole(low, high, unit),
                    T::Switch => Takes::Switch,
                    T::Text => Takes::Text,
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

/// The events the server raises or hears by name: what the world and the script host tell the
/// resources (each a constant beside the code that uses it), and the orders to games and the
/// games' answer (`romevi_session::order`).
pub fn events() -> Vec<&'static str> {
    crate::world::EVENTS
        .iter()
        .chain(crate::resources::EVENTS)
        .chain(&romevi_session::order::NAMES)
        .chain(&[romevi_session::order::SPAWNED])
        .copied()
        .collect()
}

/// Whether the server would start with a server.cfg holding only `line`: the reference checks
/// every directive and setting example it shows so (`crates/romevi-api`).
pub fn check_config_line(line: &str) -> anyhow::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    // A folder of this call's own: the process, a count and a random number tell it apart from
    // any other call, in this process or another.
    static CALLS: AtomicU64 = AtomicU64::new(0);
    let mut random = [0; 8];
    getrandom::fill(&mut random).map_err(|error| anyhow::anyhow!("{error}"))?;
    let folder = std::env::temp_dir().join(format!(
        "{CONFIG_FOLDER}{}-{}-{:016x}",
        std::process::id(),
        CALLS.fetch_add(1, Ordering::Relaxed),
        u64::from_le_bytes(random)
    ));
    // `create_dir`, not `create_dir_all`: it fails rather than share a folder that is there.
    std::fs::create_dir(&folder)?;
    let file = folder.join("server.cfg");
    // A `set verbosity` line changes the log's level as it is read: put it back.
    let level = crate::log::level();
    let loaded = std::fs::write(&file, format!("{line}\n"))
        .map_err(anyhow::Error::from)
        .and_then(|()| crate::config::Settings::load(&file, &REGISTRY).map(drop));
    crate::log::set_level(level);
    std::fs::remove_dir_all(&folder)?;
    loaded
}

/// How the folders [`check_config_line`] makes are named.
const CONFIG_FOLDER: &str = "romevi-config-line-";

/// The most entities the server keeps, all resources and players together.
pub const MAX_ENTITIES: usize = crate::world::entities::MAX_ENTITIES;

/// What a shared-world setting is when nothing sets it, as the server reads it.
pub fn world_setting_default(name: &str) -> Option<String> {
    crate::world::default_of(name)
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
    fn the_reference_reads_server_cfg_s_lines_and_settings_as_typed_lists() {
        let directives = super::directives();
        for name in [
            "exec",
            "ensure",
            "set",
            "sets",
            "sv_hostname",
            "endpoint_add_udp",
        ] {
            assert!(directives.contains(&name), "{name}");
        }
        assert!(!directives.contains(&"kick"), "a console command only");
        let settings = super::server_settings();
        for name in [
            "license_key",
            "voice_radius",
            "verbosity",
            "world_population",
        ] {
            assert!(settings.contains(&name), "{name}");
        }
        assert!(!settings.contains(&"telemetry"), "a world setting");
        assert!(super::restart_settings().contains(&"license_key"));
        assert_eq!(
            super::start_only(),
            ["endpoint_add_udp", "endpoint_add_tcp", "add_blocked_name"]
        );
    }

    /// The string literals of `text`, in order.
    fn literals(text: &str) -> Vec<&str> {
        let mut found = Vec::new();
        let mut rest = text;
        while let Some(start) = rest.find('"') {
            let after = &rest[start + 1..];
            let Some(end) = after.find('"') else { break };
            found.push(&after[..end]);
            rest = &after[end + 1..];
        }
        found
    }

    /// The event names a source file's code (its test module left out) writes: `"romevi:..."`
    /// literals, and the plain names it raises (`Event::new("name", ...)`).
    fn written_events(text: &str, names: &mut std::collections::BTreeSet<String>) {
        // The code ends at the first test module written inside the file.
        let marker = "#[cfg(test)]\nmod ";
        let code = text
            .match_indices(marker)
            .find(|(at, _)| {
                let rest = &text[at + marker.len()..];
                rest.lines()
                    .next()
                    .is_some_and(|line| line.trim_end().ends_with('{'))
            })
            .map_or(text, |(at, _)| &text[..at]);
        for literal in literals(code) {
            if let Some(rest) = literal.strip_prefix("romevi:")
                && !rest.is_empty()
                && rest
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"+-_".contains(&byte))
            {
                names.insert(literal.to_owned());
            }
        }
        let raise = "Event::new(\"";
        for (at, _) in code.match_indices(raise) {
            let after = &code[at + raise.len()..];
            if let Some(end) = after.find('"') {
                names.insert(after[..end].to_owned());
            }
        }
    }

    /// Every `.rs` file under `folder`.
    fn sources(folder: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                found.push(path);
            }
        }
    }

    #[test]
    fn the_events_list_holds_every_event_the_code_names() {
        let mut files = Vec::new();
        sources(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );
        let mut written = std::collections::BTreeSet::new();
        for file in files {
            let name = file.file_name().unwrap().to_string_lossy().into_owned();
            let in_tests_folder = file.components().any(|part| part.as_os_str() == "tests");
            if name == "tests.rs" || name.ends_with("_tests.rs") || in_tests_folder {
                continue;
            }
            let text = std::fs::read_to_string(&file)
                .unwrap()
                .replace("\r\n", "\n");
            written_events(&text, &mut written);
        }
        // The list names constants, so it holds nothing the code lost; a name written by hand
        // and left out of it is what this finds.
        let listed: std::collections::BTreeSet<String> =
            super::events().into_iter().map(str::to_owned).collect();
        let unlisted: Vec<_> = written.difference(&listed).collect();
        assert!(
            unlisted.is_empty(),
            "not in world::EVENTS, resources::EVENTS or the orders: {unlisted:?}"
        );
    }

    #[test]
    fn every_world_setting_has_a_default() {
        for (name, _) in super::world_settings() {
            assert!(super::world_setting_default(name).is_some(), "{name}");
        }
    }

    #[test]
    fn a_config_line_is_checked_as_the_server_would_read_it() {
        let level = crate::log::level();
        assert!(super::check_config_line("sv_maxclients 8").is_ok());
        assert!(super::check_config_line("sv_maxclients 1000").is_err());
        // Whether or not it is taken, the log keeps its level.
        let _ = super::check_config_line("set verbosity debug");
        assert_eq!(crate::log::level(), level);
        // Nothing is left behind.
        let ours = format!("{}{}-", super::CONFIG_FOLDER, std::process::id());
        let left: Vec<_> = std::fs::read_dir(std::env::temp_dir())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(&ours))
            .collect();
        assert!(left.is_empty(), "{left:?}");
    }
}
