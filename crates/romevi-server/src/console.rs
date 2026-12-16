// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server console: commands typed into the server's window. In a terminal it is an editor
//! with completion (Tab), hints and history (see `editor`); without one (a service, a pipe) it
//! reads plain lines. The log prints above it.
//!
//! The server's own commands are below (`builtins`); resources add theirs with
//! `Command.Register`, whose options (help, params, flags) tell completion and `help` their
//! arguments.
use crate::{
    Shared,
    log::{self, Level},
};
use romevi_script::{CommandInfo, CommandOption, CommandParam, CommandSpec, ParamKind, ace};
use std::{
    io::{BufRead, IsTerminal},
    path::PathBuf,
    sync::{Arc, OnceLock, atomic::Ordering},
};

mod editor;
#[cfg(test)]
mod help_pins;

/// Resources and their commands, as the resource worker last published them.
#[derive(Clone, Default)]
pub struct Catalog {
    pub resources: Vec<ResourceState>,
    /// Category folders (`[core]`) in the resources folder; `ensure [core]` runs what is inside.
    pub categories: Vec<String>,
    pub commands: Vec<CommandInfo>,
}

#[derive(Clone, Debug)]
pub struct ResourceState {
    pub name: String,
    pub state: State,
    /// An asset from the portal, not a folder.
    pub from_portal: bool,
    /// The category folders it is in (`[core]/[jobs]`), if any.
    pub category: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    Stopped,
    Failed(String),
}

/// Closes the server (the `quit` command, Ctrl+C twice, Ctrl+D): given why.
pub type Quit = Arc<dyn Fn(&str) + Send + Sync>;

/// A command of the server's own.
pub(crate) struct Builtin {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub group: &'static str,
    pub spec: CommandSpec,
    /// Run by the resource worker (resources and moderation), not here.
    pub forward: bool,
}

fn param(name: &str, kind: ParamKind, optional: bool, help: &str) -> CommandParam {
    CommandParam {
        name: name.into(),
        help: Some(help.into()),
        kind,
        optional,
        choices: Vec::new(),
    }
}

fn choice(name: &str, choices: &[&str], optional: bool, help: &str) -> CommandParam {
    CommandParam {
        choices: choices.iter().map(|c| (*c).to_owned()).collect(),
        ..param(name, ParamKind::String, optional, help)
    }
}

fn spec(help: &str, params: Vec<CommandParam>) -> CommandSpec {
    CommandSpec {
        help: Some(help.into()),
        params,
        options: Vec::<CommandOption>::new(),
    }
}

/// Settings server.cfg holds that only change with a restart.
pub(crate) const RESTART_SETTINGS: [&str; 4] = [
    "license_key",
    "endpoint_add_tcp",
    "endpoint_add_udp",
    "world_weather",
];

pub(crate) fn builtins() -> &'static [Builtin] {
    static LIST: OnceLock<Vec<Builtin>> = OnceLock::new();
    LIST.get_or_init(|| {
        use ParamKind::*;
        let b = |name, aliases, group, spec, forward| Builtin {
            name,
            aliases,
            group,
            spec,
            forward,
        };
        vec![
            b(
                "help",
                &["?"],
                "Server",
                spec(
                    "List commands, or explain one",
                    vec![param("command", String, true, "A command to explain")],
                ),
                false,
            ),
            b(
                "status",
                &[],
                "Server",
                spec(
                    "The server at a glance: name, address, server key, connections, players, resources",
                    vec![],
                ),
                false,
            ),
            b(
                "verbosity",
                &["loglevel"],
                "Server",
                spec(
                    "How much the log shows, overall or for one topic",
                    vec![
                        choice(
                            "level",
                            &["error", "warn", "info", "debug", "trace", "default"],
                            true,
                            "error, warn, info (the default), debug or trace",
                        ),
                        param(
                            "topic",
                            String,
                            true,
                            "Only this topic (player, resource, script, hook, event...)",
                        ),
                    ],
                ),
                false,
            ),
            b(
                "clear",
                &["cls"],
                "Server",
                spec("Clear the screen", vec![]),
                false,
            ),
            b(
                "quit",
                &["exit", "shutdown"],
                "Server",
                spec(
                    "Stop the resources, tell the portal, and close the server",
                    vec![],
                ),
                false,
            ),
            b(
                "exec",
                &[],
                "Server",
                spec(
                    "Run a .cfg file's lines as console commands",
                    vec![param(
                        "file",
                        String,
                        false,
                        "A file in server.cfg's folder, such as permissions.cfg",
                    )],
                ),
                false,
            ),
            b(
                "players",
                &["who"],
                "Players",
                spec("Who is on the server", vec![]),
                false,
            ),
            b(
                "kick",
                &[],
                "Players",
                spec(
                    "Remove a player; they can join again",
                    vec![
                        param(
                            "player",
                            Player,
                            false,
                            "The player's id (players lists them)",
                        ),
                        param("reason", Text, true, "Shown to them"),
                    ],
                ),
                true,
            ),
            b(
                "ban",
                &[],
                "Players",
                spec(
                    "Remove a player and keep their account out",
                    vec![
                        param(
                            "player",
                            Player,
                            false,
                            "The player's id (players lists them)",
                        ),
                        param("reason", Text, true, "Shown to them and kept with the ban"),
                    ],
                ),
                true,
            ),
            b(
                "unban",
                &[],
                "Players",
                spec(
                    "Let a banned account back in",
                    vec![param(
                        "account",
                        Number,
                        false,
                        "The account number the ban printed",
                    )],
                ),
                true,
            ),
            b(
                "admins",
                &[],
                "Players",
                spec("Who may run admin commands", vec![]),
                false,
            ),
            b(
                "admin",
                &[],
                "Players",
                spec(
                    "Let a portal account run admin commands, or stop it (until restart)",
                    vec![
                        choice("action", &["add", "remove"], false, "add or remove"),
                        param("account", String, false, "The portal account id"),
                    ],
                ),
                false,
            ),
            b(
                "money",
                &[],
                "Players",
                spec(
                    "A player's cash and bank, or change one",
                    vec![
                        param(
                            "player",
                            Player,
                            false,
                            "The player's id (players lists them)",
                        ),
                        choice("account", &["cash", "bank"], true, "cash or bank"),
                        choice(
                            "action",
                            &["set", "add", "remove"],
                            true,
                            "set, add or remove",
                        ),
                        param(
                            "amount",
                            Integer,
                            true,
                            "Whole dollars, 0 to 2147483647",
                        ),
                    ],
                ),
                false,
            ),
            b(
                "add_ace",
                &[],
                "Permissions",
                spec(
                    "Allow or deny a principal an object (until restart)",
                    vec![
                        param(
                            "principal",
                            String,
                            false,
                            "group.admin, identifier.account:<id>, resource.<name>, player.<id>",
                        ),
                        param("object", String, false, "command, command.kick, ..."),
                        choice("decision", &["allow", "deny"], false, "allow or deny"),
                    ],
                ),
                false,
            ),
            b(
                "remove_ace",
                &[],
                "Permissions",
                spec(
                    "Remove an ACE added before",
                    vec![
                        param("principal", String, false, "As it was added"),
                        param("object", String, false, "As it was added"),
                        choice("decision", &["allow", "deny"], false, "allow or deny"),
                    ],
                ),
                false,
            ),
            b(
                "add_principal",
                &[],
                "Permissions",
                spec(
                    "Make a principal inherit another's ACEs (until restart)",
                    vec![
                        param(
                            "principal",
                            String,
                            false,
                            "identifier.account:<id>, player.<id>, group.<name>...",
                        ),
                        param("parent", String, false, "The group it joins: group.admin"),
                    ],
                ),
                false,
            ),
            b(
                "remove_principal",
                &[],
                "Permissions",
                spec(
                    "Stop a principal inheriting from another",
                    vec![
                        param("principal", String, false, "As it was added"),
                        param("parent", String, false, "As it was added"),
                    ],
                ),
                false,
            ),
            b(
                "list_aces",
                &[],
                "Permissions",
                spec("Every ACE: principal, object, allow or deny", vec![]),
                false,
            ),
            b(
                "list_principals",
                &[],
                "Permissions",
                spec("Which principal inherits from which", vec![]),
                false,
            ),
            b(
                "test_ace",
                &[],
                "Permissions",
                spec(
                    "Whether a principal is allowed an object, and why",
                    vec![
                        param("principal", String, false, "identifier.account:<id>, ..."),
                        param("object", String, false, "command.kick, ..."),
                    ],
                ),
                false,
            ),
            b(
                "resources",
                &["res"],
                "Resources",
                spec("Every resource, running or not", vec![]),
                false,
            ),
            b(
                "start",
                &[],
                "Resources",
                spec(
                    "Start a resource, or every resource in a [category], from its files",
                    vec![param(
                        "resource",
                        Resource,
                        false,
                        "Its folder's name, or a [category]",
                    )],
                ),
                true,
            ),
            b(
                "stop",
                &[],
                "Resources",
                spec(
                    "Stop a resource, or every resource in a [category]",
                    vec![param(
                        "resource",
                        Resource,
                        false,
                        "A running resource, or a [category]",
                    )],
                ),
                true,
            ),
            b(
                "restart",
                &[],
                "Resources",
                spec(
                    "Stop a resource (or a [category]) and start it again from its files",
                    vec![param(
                        "resource",
                        Resource,
                        false,
                        "A running resource, or a [category]",
                    )],
                ),
                true,
            ),
            b(
                "ensure",
                &[],
                "Resources",
                spec(
                    "Start a resource (or a [category]), or restart it when it runs",
                    vec![param(
                        "resource",
                        Resource,
                        false,
                        "Its folder's name, or a [category]",
                    )],
                ),
                true,
            ),
            b(
                "refresh",
                &[],
                "Resources",
                spec("Restart every resource from its files", vec![]),
                true,
            ),
            b(
                "hostname",
                &["sv_hostname"],
                "Settings",
                spec(
                    "The server's name, or change it",
                    vec![param(
                        "name",
                        Text,
                        true,
                        "The new name (up to 64 characters)",
                    )],
                ),
                false,
            ),
            b(
                "maxclients",
                &["sv_maxclients"],
                "Settings",
                spec(
                    "Player slots, or change them",
                    vec![param(
                        "slots",
                        Number,
                        true,
                        "2 up to what the license's plan allows",
                    )],
                ),
                false,
            ),
            b(
                "voice_radius",
                &[],
                "Settings",
                spec(
                    "How far voices carry, or change it",
                    vec![param("metres", Number, true, "1 to 100")],
                ),
                false,
            ),
            b(
                "set",
                &["setr", "sets"],
                "Settings",
                spec(
                    "List variables and settings, show one, or set it",
                    vec![
                        param(
                            "variable",
                            String,
                            true,
                            "A setting or a variable resources read with Server.GetSetting",
                        ),
                        param("value", Text, true, "The new value"),
                    ],
                ),
                false,
            ),
            b(
                "unset",
                &[],
                "Settings",
                spec(
                    "Remove a variable",
                    vec![param("variable", String, false, "A variable set before")],
                ),
                false,
            ),
        ]
    })
}

pub(crate) fn builtin(name: &str) -> Option<&'static Builtin> {
    let name = name.trim_start_matches('/');
    builtins().iter().find(|b| {
        b.name.eq_ignore_ascii_case(name) || b.aliases.iter().any(|a| a.eq_ignore_ascii_case(name))
    })
}

/// A command's description: the server's own, or what a resource registered.
pub(crate) fn spec_of(shared: &Shared, name: &str) -> Option<(String, CommandSpec)> {
    if let Some(b) = builtin(name) {
        return Some((b.name.to_owned(), b.spec.clone()));
    }
    let name = name.trim_start_matches('/');
    let catalog = shared.console.read().ok()?;
    let command = catalog.commands.iter().find(|c| c.name == name)?;
    Some((
        command.name.clone(),
        command.spec.clone().unwrap_or_default(),
    ))
}

// ---- Output: command answers print straight away, whatever the verbosity. ----

const GREEN: &str = "\x1b[38;5;78m";
const RED: &str = "\x1b[38;5;203m";
const YELLOW: &str = "\x1b[38;5;221m";
const DIM: &str = "\x1b[38;5;244m";
const BOLD: &str = "\x1b[1m";
const RESET: &str = "\x1b[0m";

fn paint(color: &str, text: &str) -> String {
    if log::color() {
        format!("{color}{text}{RESET}")
    } else {
        text.to_owned()
    }
}

fn say(text: &str) {
    println!("{text}");
}

fn fail(text: &str) {
    say(&paint(RED, &format!("✗ {text}")));
}

fn done(text: &str) {
    say(&paint(GREEN, &format!("✓ {text}")));
}

fn heading(text: &str) {
    say(&paint(BOLD, text));
}

pub(crate) enum Flow {
    Continue,
    Quit,
}

/// Runs one console line.
pub(crate) fn execute(shared: &Arc<Shared>, line: &str) -> Flow {
    let line = line.trim();
    if line.is_empty() {
        return Flow::Continue;
    }
    let words: Vec<&str> = line.split_whitespace().collect();
    let name = words[0].trim_start_matches('/');
    let rest = &words[1..];
    if let Some(command) = builtin(name) {
        if let Err(why) = command
            .spec
            .parse(command.name, &rest.join(" "), |id| player_here(shared, id))
        {
            fail(&why);
            return Flow::Continue;
        }
        debug!("command", "console ran {line}");
        if command.forward {
            forward(shared, &format!("{} {}", command.name, rest.join(" ")));
            return Flow::Continue;
        }
        return run(shared, command.name, rest);
    }
    let known = shared
        .console
        .read()
        .map(|c| c.commands.iter().any(|c| c.name == name))
        .unwrap_or(false);
    if known {
        forward(shared, line.trim_start_matches('/'));
    } else {
        match closest(shared, name) {
            Some(near) => fail(&format!(
                "there is no command {name}; did you mean {near}? Type help for the list"
            )),
            None => fail(&format!(
                "there is no command {name}; type help for the list"
            )),
        }
    }
    Flow::Continue
}

fn forward(shared: &Shared, line: &str) {
    match shared.resources.get() {
        Some(service) if service.console(line.trim().to_owned()) => {}
        Some(_) => fail("the resources are busy; try again in a moment"),
        None => fail("resources are not running on this server"),
    }
}

fn player_here(shared: &Shared, id: u64) -> bool {
    let lobby = shared.lobby.lock().unwrap_or_else(|e| e.into_inner());
    lobby
        .seats
        .get(&romevi_session::PlayerId::new(id))
        .is_some_and(|seat| seat.left.is_none())
}

/// Every command name the console knows: the server's and the resources'.
pub(crate) fn command_names(shared: &Shared) -> Vec<(String, Option<String>, bool)> {
    let mut names: Vec<(String, Option<String>, bool)> = builtins()
        .iter()
        .map(|b| (b.name.to_owned(), b.spec.help.clone(), false))
        .collect();
    if let Ok(catalog) = shared.console.read() {
        for command in &catalog.commands {
            if builtin(&command.name).is_none() {
                let help = command
                    .spec
                    .as_ref()
                    .and_then(|s| s.help.clone())
                    .unwrap_or_else(|| format!("from {}", command.resource));
                names.push((command.name.clone(), Some(help), true));
            }
        }
    }
    names
}

/// The nearest command name to a mistyped one, if any is close.
fn closest(shared: &Shared, typed: &str) -> Option<String> {
    let typed = typed.to_ascii_lowercase();
    command_names(shared)
        .into_iter()
        .map(|(name, _, _)| (distance(&typed, &name), name))
        .filter(|(d, name)| *d <= 2.max(name.len() / 4))
        .min()
        .map(|(_, name)| name)
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let next = (row[j + 1] + 1)
                .min(row[j] + 1)
                .min(previous + usize::from(ca != *cb));
            previous = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

fn run(shared: &Arc<Shared>, name: &str, args: &[&str]) -> Flow {
    match name {
        "help" => help(shared, args.first().copied()),
        "status" => status(shared),
        "verbosity" => verbosity(args),
        "clear" => {
            if log::color() {
                print!("\x1b[2J\x1b[3J\x1b[H");
            }
        }
        "quit" => return Flow::Quit,
        "players" => players(shared),
        "admins" => admins(shared),
        "admin" => admin(shared, args[0], args[1]),
        "exec" => return exec(shared, args[0]),
        "add_ace" | "remove_ace" | "add_principal" | "remove_principal" => {
            permission(shared, &format!("{name} {}", args.join(" ")))
        }
        "list_aces" => list_aces(shared),
        "list_principals" => list_principals(shared),
        "test_ace" => test_ace(shared, args[0], args[1]),
        "money" => match crate::money::command(shared, args, "the console") {
            Ok(text) => done(&text),
            Err(why) => fail(&why),
        },
        "resources" => resources(shared),
        "hostname" => hostname(shared, &args.join(" ")),
        "maxclients" => slots(shared, args.first().copied()),
        "voice_radius" => voice(shared, args.first().copied()),
        "set" => set(
            shared,
            args.first().copied(),
            &args.get(1..).unwrap_or_default().join(" "),
        ),
        "unset" => unset(shared, args[0]),
        _ => fail("that command is not available here"),
    }
    Flow::Continue
}

fn help(shared: &Shared, about: Option<&str>) {
    if let Some(name) = about {
        let Some((name, spec)) = spec_of(shared, name) else {
            fail(&format!("there is no command {name}"));
            return;
        };
        heading(&spec.usage(&name));
        if let Some(text) = &spec.help {
            say(&format!("  {text}"));
        }
        for p in &spec.params {
            let extra = if p.choices.is_empty() {
                String::new()
            } else {
                format!(" ({})", p.choices.join(", "))
            };
            say(&format!(
                "  {}  {}{extra}",
                paint(YELLOW, &format!("{:<12}", p.name)),
                p.help.as_deref().unwrap_or("")
            ));
        }
        for o in &spec.options {
            let flag = match &o.value {
                Some(v) => format!("--{} <{v}>", o.name),
                None => format!("--{}", o.name),
            };
            say(&format!(
                "  {}  {}",
                paint(YELLOW, &format!("{flag:<12}")),
                o.help.as_deref().unwrap_or("")
            ));
        }
        if name == "verbosity" {
            for level in Level::ALL {
                say(&format!(
                    "  {}  {}",
                    paint(DIM, &format!("{:<12}", level.name())),
                    level.describe()
                ));
            }
            say(&paint(
                DIM,
                &format!("  topics: {}", log::TOPICS.map(|(t, _)| t).join(", ")),
            ));
        }
        return;
    }
    let mut group = "";
    for b in builtins() {
        if b.group != group {
            group = b.group;
            heading(&format!("\n{group}"));
        }
        let usage = b.spec.usage(b.name);
        say(&format!(
            "  {}  {}",
            paint(GREEN, &format!("{usage:<34}")),
            paint(DIM, b.spec.help.as_deref().unwrap_or(""))
        ));
    }
    let catalog = shared
        .console
        .read()
        .map(|c| c.commands.clone())
        .unwrap_or_default();
    let theirs: Vec<_> = catalog
        .iter()
        .filter(|c| builtin(&c.name).is_none())
        .collect();
    if !theirs.is_empty() {
        heading("\nFrom resources");
        for c in theirs {
            let usage = c
                .spec
                .as_ref()
                .map_or_else(|| c.name.clone(), |s| s.usage(&c.name));
            let help = c
                .spec
                .as_ref()
                .and_then(|s| s.help.clone())
                .unwrap_or_default();
            let admin = if c.restricted { " · admins" } else { "" };
            say(&format!(
                "  {}  {}",
                paint(GREEN, &format!("{usage:<34}")),
                paint(DIM, &format!("{help} ({}{admin})", c.resource))
            ));
        }
    }
    say(&paint(
        DIM,
        "\nTab completes, → accepts a hint, ↑ goes back through history. help <command> explains one.",
    ));
}

fn status(shared: &Shared) {
    let (players, reconnecting, buckets) = {
        let lobby = shared.lobby.lock().unwrap_or_else(|e| e.into_inner());
        let playing = lobby
            .seats
            .values()
            .filter(|s| s.left.is_none() && s.connection != 0)
            .count();
        // The routing buckets other than 0, with how many players each has.
        let buckets: Vec<(u32, usize)> = lobby
            .entities
            .routing
            .open_buckets()
            .into_iter()
            .filter(|b| *b != 0)
            .map(|b| {
                let inside = lobby
                    .players
                    .keys()
                    .filter(|id| lobby.entities.routing.bucket_of(**id) == b)
                    .count();
                (b, inside)
            })
            .collect();
        (playing, lobby.seats.len() - playing, buckets)
    };
    let catalog = shared
        .console
        .read()
        .map(|c| c.resources.clone())
        .unwrap_or_default();
    let running = catalog.iter().filter(|r| r.state == State::Running).count();
    let failed = catalog
        .iter()
        .filter(|r| matches!(r.state, State::Failed(_)))
        .count();
    let up = shared.started.elapsed().as_secs();
    heading(&shared.name());
    say(&format!("  address     UDP {}", shared.address));
    say(&format!("  server key  {}", shared.server_key));
    say(&format!(
        "  connections {} (games, launchers and looks at the server)",
        shared.endpoint.connections()
    ));
    say(&format!(
        "  players     {players}/{} (the license allows {}){}",
        shared.capacity.load(Ordering::Acquire),
        shared.slot_limit.load(Ordering::Acquire),
        if reconnecting > 0 {
            format!(" · {reconnecting} reconnecting")
        } else {
            String::new()
        }
    ));
    let [syncs, nanos, held, received, sent] = shared.load.read();
    if let (Some(each), Some(locked), Some(into), Some(out)) = (
        nanos.checked_div(syncs),
        held.checked_div(syncs),
        received.checked_div(syncs),
        sent.checked_div(syncs),
    ) {
        say(&format!(
            "  syncs       {syncs} answered · {} µs each, {} µs under the world's lock · {into} B in, {out} B out each",
            each / 1000,
            locked / 1000
        ));
    }
    if !buckets.is_empty() {
        const SHOWN: usize = 8;
        let mut listed: Vec<String> = buckets
            .iter()
            .take(SHOWN)
            .map(|(b, inside)| format!("{b} ({inside})"))
            .collect();
        if buckets.len() > SHOWN {
            listed.push(format!("{} more", buckets.len() - SHOWN));
        }
        say(&format!(
            "  buckets     {} open besides 0 · {}",
            buckets.len(),
            listed.join(", ")
        ));
    }
    say(&format!(
        "  resources   {running} running{}",
        if failed > 0 {
            paint(RED, &format!(" · {failed} failed"))
        } else {
            String::new()
        }
    ));
    say(&format!(
        "  voice       {}",
        shared
            .voice_radius()
            .map_or("off".to_owned(), |r| format!("{r} m"))
    ));
    say(&format!(
        "  up for      {}h {:02}m {:02}s",
        up / 3600,
        up % 3600 / 60,
        up % 60
    ));
    say(&format!("  verbosity   {}", log::level().name()));
}

fn verbosity(args: &[&str]) {
    match args {
        [] => {
            say(&format!(
                "Overall: {} ({})",
                paint(GREEN, log::level().name()),
                log::level().describe()
            ));
            for (topic, level) in log::topic_levels() {
                say(&format!("  {topic:<10} {}", level.name()));
            }
            say(&paint(
                DIM,
                "verbosity <level> [topic]: error, warn, info, debug, trace; default clears a topic's own",
            ));
        }
        [level] if *level == "default" => {
            log::set_level(Level::Info);
            done("the log shows info and above");
        }
        [level] => {
            let level = Level::parse(level).unwrap_or(Level::Info);
            log::set_level(level);
            info!("setting", "verbosity is {} now", level.name());
            done(&format!(
                "the log shows {} and above: {}",
                level.name(),
                level.describe()
            ));
        }
        [level, topic, ..] => {
            let wanted = if *level == "default" {
                None
            } else {
                Level::parse(level)
            };
            if log::set_topic_level(topic, wanted) {
                match wanted {
                    Some(level) => done(&format!("{topic} shows {} and above", level.name())),
                    None => done(&format!("{topic} follows the overall level again")),
                }
            } else {
                fail(&format!(
                    "there is no topic {topic}; topics: {}",
                    log::TOPICS.map(|(t, _)| t).join(", ")
                ));
            }
        }
    }
}

fn players(shared: &Shared) {
    let lobby = shared.lobby.lock().unwrap_or_else(|e| e.into_inner());
    if lobby.seats.is_empty() {
        say("No one is on the server.");
        return;
    }
    heading(&format!(
        "{} of {} slots",
        lobby.seats.len(),
        shared.capacity.load(Ordering::Acquire)
    ));
    for (id, seat) in &lobby.seats {
        let name = lobby.players.get(id).map_or("?", |p| p.name.as_str());
        let admin = if shared.is_admin(*id, seat) {
            paint(YELLOW, " admin")
        } else {
            String::new()
        };
        let state = if seat.left.is_some() || seat.connection == 0 {
            paint(DIM, " reconnecting")
        } else {
            String::new()
        };
        let account = seat
            .account
            .as_deref()
            .map_or_else(String::new, |a| paint(DIM, &format!("  account {a}")));
        let bucket = match lobby.entities.routing.bucket_of(*id) {
            0 => String::new(),
            b => paint(YELLOW, &format!(" bucket {b}")),
        };
        say(&format!(
            "  {:>3}  {name:<20}{admin}{state}{bucket}{account}",
            id.get()
        ));
    }
}

fn admins(shared: &Shared) {
    let permissions = shared.permissions.read().unwrap_or_else(|e| e.into_inner());
    match permissions.owner() {
        Some(owner) => say(&format!(
            "  {owner}  {}",
            paint(DIM, "owner (from the license)")
        )),
        None => say(&paint(DIM, "  The portal did not name an owner.")),
    }
    for (child, _) in permissions
        .links()
        .filter(|(_, parent)| *parent == ace::ADMINS)
    {
        let shown = child.strip_prefix("identifier.account:").unwrap_or(child);
        say(&format!(
            "  {shown}  {}",
            paint(
                DIM,
                "in group.admin (permissions.cfg, the console or a resource)"
            )
        ));
    }
}

fn admin(shared: &Shared, action: &str, account: &str) {
    let valid = !account.is_empty()
        && account.len() <= 64
        && account
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !valid {
        fail("an account id is letters, digits, - and _ (as the portal shows it)");
        return;
    }
    let (child, parent) = (
        format!("identifier.account:{account}"),
        ace::ADMINS.to_owned(),
    );
    let adding = action.eq_ignore_ascii_case("add");
    let change = if adding {
        ace::Change::AddPrincipal { child, parent }
    } else {
        ace::Change::RemovePrincipal { child, parent }
    };
    let result = shared
        .permissions
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .apply(&change);
    match result {
        Ok(_) if adding => {
            info!(
                "admin",
                "account {account} may run admin commands (until the server restarts)"
            );
            done(&format!(
                "{account} is an admin until the server restarts; add it to permissions.cfg to keep it"
            ));
        }
        Ok(_) => {
            info!(
                "admin",
                "account {account} may no longer run admin commands"
            );
            done(&format!("{account} is no longer an admin"));
        }
        Err(_) if adding => fail(&format!("{account} is already an admin")),
        Err(_) => fail(&format!("{account} is not a listed admin")),
    }
}

/// server.cfg lines that only mean something when the server starts.
pub(crate) const START_ONLY: [&str; 3] =
    ["endpoint_add_tcp", "endpoint_add_udp", "add_blocked_name"];

thread_local! {
    /// How deep `exec` runs files that `exec` others: a file cannot run itself forever.
    static EXEC_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// `exec file.cfg`: each line of a file in server.cfg's folder, as if typed here. Settings
/// change live; ensure, add_ace and the rest work as on the console.
fn exec(shared: &Arc<Shared>, file: &str) -> Flow {
    let Some(directory) = shared.config_directory.get() else {
        fail("this server has no server.cfg folder to read files from");
        return Flow::Continue;
    };
    let read = (|| {
        let root = directory
            .canonicalize()
            .map_err(|e| format!("{}: {e}", directory.display()))?;
        let path = root.join(file);
        if !path.is_file() {
            return Err(format!(
                "there is no file {file} in {} (exec reads files in server.cfg's folder)",
                directory.display()
            ));
        }
        let path = path.canonicalize().map_err(|e| format!("{file}: {e}"))?;
        if !path.starts_with(&root) {
            return Err(format!("{file} is outside server.cfg's folder"));
        }
        if std::fs::metadata(&path)
            .map_err(|e| format!("{file}: {e}"))?
            .len()
            > 65536
        {
            return Err(format!("{file} is over 64 KiB"));
        }
        std::fs::read_to_string(&path).map_err(|e| format!("{file} could not be read: {e}"))
    })();
    let text = match read {
        Ok(text) => text,
        Err(why) => {
            fail(&why);
            return Flow::Continue;
        }
    };
    if EXEC_DEPTH.get() >= 8 {
        fail(&format!(
            "{file}: exec goes more than 8 files deep (does a file exec itself?)"
        ));
        return Flow::Continue;
    }
    EXEC_DEPTH.set(EXEC_DEPTH.get() + 1);
    let mut ran = 0;
    let mut flow = Flow::Continue;
    for (index, line) in text.lines().enumerate() {
        let words = match crate::config::words(line) {
            Ok(words) => words,
            Err(error) => {
                fail(&format!("{file}:{}: {error}", index + 1));
                continue;
            }
        };
        let Some(first) = words.first() else {
            continue;
        };
        if START_ONLY.contains(&first.as_str()) {
            fail(&format!(
                "{file}:{}: {first} is read when the server starts; change it in server.cfg and restart",
                index + 1
            ));
            continue;
        }
        let command = words.join(" ");
        say(&paint(DIM, &format!("  {file}:{} › {command}", index + 1)));
        ran += 1;
        if let Flow::Quit = execute(shared, &command) {
            flow = Flow::Quit;
            break;
        }
    }
    EXEC_DEPTH.set(EXEC_DEPTH.get() - 1);
    info!(
        "setting",
        "ran {file} ({ran} line{})",
        if ran == 1 { "" } else { "s" }
    );
    flow
}

/// `add_ace`, `remove_ace`, `add_principal`, `remove_principal`: until the server restarts.
fn permission(shared: &Shared, line: &str) {
    let change = match ace::Change::parse(line) {
        Some(Ok(change)) => change,
        Some(Err(why)) => return fail(&why),
        None => return fail("that is not a permission command"),
    };
    let result = shared
        .permissions
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .apply(&change);
    match result {
        Ok(what) => {
            info!("admin", "console: {what}");
            done(&format!(
                "{what} (until the server restarts; put the line in permissions.cfg to keep it)"
            ));
        }
        Err(why) => fail(&why),
    }
}

fn list_aces(shared: &Shared) {
    let permissions = shared.permissions.read().unwrap_or_else(|e| e.into_inner());
    for ace in permissions.aces() {
        let decision = if ace.allow {
            paint(GREEN, "allow")
        } else {
            paint(RED, "deny")
        };
        say(&format!(
            "  {:<36} {:<28} {decision}",
            ace.principal, ace.object
        ));
    }
}

fn list_principals(shared: &Shared) {
    let permissions = shared.permissions.read().unwrap_or_else(|e| e.into_inner());
    if let Some(owner) = permissions.owner() {
        say(&format!(
            "  {:<36} {}  {}",
            format!("identifier.account:{owner}"),
            ace::ADMINS,
            paint(DIM, "owner (from the license)")
        ));
    }
    let mut any = permissions.owner().is_some();
    for (child, parent) in permissions.links() {
        say(&format!("  {child:<36} {parent}"));
        any = true;
    }
    if !any {
        say(&paint(
            DIM,
            "  None. add_principal <principal> <parent> adds one (add_principal identifier.account:<id> group.admin).",
        ));
    }
}

fn test_ace(shared: &Shared, principal: &str, object: &str) {
    if let Err(why) = ace::check_principal(principal).and_then(|()| ace::check_object(object)) {
        return fail(&why);
    }
    let permissions = shared.permissions.read().unwrap_or_else(|e| e.into_inner());
    let principals = [principal.to_owned()];
    let through = permissions
        .expand(&principals)
        .into_iter()
        .collect::<Vec<_>>()
        .join(", ");
    match permissions.decision(&principals, object) {
        Some(true) => done(&format!("{principal} is allowed {object} (as {through})")),
        Some(false) => fail(&format!("{principal} is denied {object} (as {through})")),
        None => fail(&format!(
            "{principal} is not allowed {object}: no ACE mentions it (as {through})"
        )),
    }
}

fn resources(shared: &Shared) {
    let list = shared
        .console
        .read()
        .map(|c| c.resources.clone())
        .unwrap_or_default();
    if list.is_empty() {
        say(
            "No resources. Put them in the resources folder and add `ensure <name>` to server.cfg.",
        );
        return;
    }
    for r in list {
        let from = if r.from_portal {
            paint(DIM, " · from the portal")
        } else if let Some(category) = &r.category {
            paint(DIM, &format!(" · {category}"))
        } else {
            String::new()
        };
        match r.state {
            State::Running => say(&format!("  {} {}{from}", paint(GREEN, "●"), r.name)),
            State::Stopped => say(&format!(
                "  {} {}{from}",
                paint(DIM, "○"),
                paint(DIM, &r.name)
            )),
            State::Failed(why) => say(&format!(
                "  {} {}{from}  {}",
                paint(RED, "✗"),
                r.name,
                paint(RED, &why)
            )),
        }
    }
}

fn hostname(shared: &Shared, name: &str) {
    if name.is_empty() {
        say(&shared.name());
        return;
    }
    if name.chars().count() > 64 || name.chars().any(char::is_control) {
        fail("a name is 1 to 64 characters on one line");
        return;
    }
    *shared
        .public_name
        .write()
        .unwrap_or_else(|e| e.into_inner()) = Some(name.to_owned());
    info!("setting", "the server is called {name} now");
    done("players see the new name; the portal's list shows the name set in Manage servers");
}

fn slots(shared: &Shared, value: Option<&str>) {
    let limit = shared.slot_limit.load(Ordering::Acquire);
    let Some(value) = value else {
        say(&format!(
            "{} slots (the license allows {limit})",
            shared.capacity.load(Ordering::Acquire)
        ));
        return;
    };
    match value.parse::<usize>() {
        Ok(n) if (2..=limit).contains(&n) => {
            shared.capacity.store(n, Ordering::Release);
            info!("setting", "player slots are {n} now");
            done(&format!("{n} slots; players already on stay"));
        }
        _ => fail(&format!(
            "slots are 2 to {limit} (what the license's plan allows)"
        )),
    }
}

fn voice(shared: &Shared, value: Option<&str>) {
    let Some(value) = value else {
        say(&shared
            .voice_radius()
            .map_or("Voice is off.".to_owned(), |r| {
                format!("Voices carry {r} m.")
            }));
        return;
    };
    match value
        .parse::<f32>()
        .map_err(|_| anyhow::anyhow!("the voice radius is 1 to 100 metres"))
        .and_then(|r| shared.set_voice_radius(r).map(|()| r))
    {
        Ok(radius) => {
            info!("setting", "voices carry {radius} m now");
            done(&format!("voices carry {radius} m"));
        }
        Err(error) => fail(&error.to_string()),
    }
}

/// Server settings by their server.cfg names, then variables.
fn set(shared: &Arc<Shared>, name: Option<&str>, value: &str) {
    let Some(name) = name else {
        heading("Settings");
        say(&format!("  {:<16} {}", "sv_hostname", shared.name()));
        say(&format!(
            "  {:<16} {}",
            "sv_maxclients",
            shared.capacity.load(Ordering::Acquire)
        ));
        say(&format!(
            "  {:<16} {}",
            "voice_radius",
            shared
                .voice_radius()
                .map_or("off".into(), |r| r.to_string())
        ));
        let variables = shared.convars.read().map(|v| v.clone()).unwrap_or_default();
        heading("Variables");
        if variables.is_empty() {
            say(&paint(
                DIM,
                "  None. set <name> <value> adds one; resources read it with Server.GetSetting.",
            ));
        }
        for (key, value) in variables {
            say(&format!("  {key:<16} {}", shown(&key, &value)));
        }
        return;
    };
    match (name, value.is_empty()) {
        ("sv_hostname" | "hostname", _) => return hostname(shared, value),
        ("sv_maxclients" | "maxclients", true) => return slots(shared, None),
        ("sv_maxclients" | "maxclients", false) => return slots(shared, Some(value)),
        ("voice_radius", true) => return voice(shared, None),
        ("voice_radius", false) => return voice(shared, Some(value)),
        _ => {}
    }
    if RESTART_SETTINGS.contains(&name) {
        fail(&format!(
            "{name} is read from server.cfg when the server starts; change it there and restart"
        ));
        return;
    }
    if value.is_empty() {
        match shared
            .convars
            .read()
            .ok()
            .and_then(|v| v.get(name).cloned())
        {
            Some(value) => say(&format!("{name} = {value}")),
            None => fail(&format!("{name} is not set")),
        }
        return;
    }
    if !(1..=64).contains(&name.len())
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b))
    {
        fail("a variable's name is up to 64 letters, digits, _ - . or :");
        return;
    }
    if value.len() > 1024 || value.chars().any(char::is_control) {
        fail("a value is up to 1024 characters on one line");
        return;
    }
    let value = value.trim_matches('"');
    // The shared world's settings take what server.cfg takes.
    if let Err(error) = crate::config::check_world_setting(name, value) {
        fail(&error.to_string());
        return;
    }
    let value = if crate::config::WORLD_SETTINGS
        .iter()
        .any(|(w, _)| *w == name)
    {
        value.trim()
    } else {
        value
    };
    if let Ok(mut variables) = shared.convars.write() {
        if variables.len() >= 256 && !variables.contains_key(name) {
            fail("at most 256 variables");
            return;
        }
        variables.insert(name.to_owned(), value.to_owned());
    }
    info!("setting", "variable {name} set");
    debug!("setting", "{name} = {}", shown(name, value));
    done(&format!("{name} = {}", shown(name, value)));
}

fn unset(shared: &Shared, name: &str) {
    let removed = shared
        .convars
        .write()
        .is_ok_and(|mut v| v.remove(name).is_some());
    if removed {
        info!("setting", "variable {name} removed");
        done(&format!("{name} removed"));
    } else {
        fail(&format!("{name} is not set"));
    }
}

/// A variable's value, hidden when its name says it is a secret.
fn shown(name: &str, value: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if ["key", "secret", "token", "password", "connection_string"]
        .iter()
        .any(|w| lower.contains(w))
    {
        "•••••• (hidden)".to_owned()
    } else {
        value.to_owned()
    }
}

impl crate::Server {
    /// Starts the console on its own thread. `history`: where the editor keeps typed lines.
    pub fn console(&self, history: Option<PathBuf>, quit: Quit) -> std::io::Result<()> {
        let shared = Arc::downgrade(&self.shared);
        std::thread::Builder::new()
            .name("romevi-console".into())
            .spawn(move || {
                if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() {
                    editor::run(shared, history, quit);
                } else {
                    plain(shared, quit);
                }
            })?;
        Ok(())
    }

    /// The most slots the license's plan allows; `maxclients` stays within it.
    pub fn set_slot_limit(&self, limit: usize) {
        self.shared.slot_limit.store(limit, Ordering::Release);
    }

    /// The folder server.cfg is in: the console's `exec` reads files there.
    pub fn set_config_directory(&self, directory: PathBuf) {
        let _ = self.shared.config_directory.set(directory);
    }

    /// Variables from server.cfg, for resources' Server.GetSetting.
    pub fn set_convars(&self, variables: impl IntoIterator<Item = (String, String)>) {
        if let Ok(mut store) = self.shared.convars.write() {
            store.extend(variables);
        }
    }

    /// Something that can stop the resources later, from any thread.
    pub fn handle(&self) -> Handle {
        Handle(Arc::downgrade(&self.shared))
    }
}

/// Stops the resources when the server closes.
#[derive(Clone)]
pub struct Handle(std::sync::Weak<Shared>);

impl Handle {
    /// Stops every resource (each runs its `onResourceStop`), waiting at most `timeout`.
    pub fn stop_resources(&self, timeout: std::time::Duration) -> bool {
        let Some(shared) = self.0.upgrade() else {
            return true;
        };
        shared
            .resources
            .get()
            .is_none_or(|service| service.shutdown(timeout))
    }
}

/// No terminal (a service, a pipe): one command per line until the input ends. The end of the
/// input does not close the server; `quit` does.
fn plain(shared: std::sync::Weak<Shared>, quit: Quit) {
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Some(server) = shared.upgrade() else {
            break;
        };
        if let Flow::Quit = execute(&server, &line) {
            drop(server);
            quit("quit");
            return;
        }
    }
}

/// Puts the terminal back as it was (the editor's raw mode off) before the process exits.
pub fn restore_terminal() {
    let _ = crossterm::terminal::disable_raw_mode();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtins_are_described_and_found_by_alias() {
        for b in builtins() {
            assert!(b.spec.check().is_ok(), "{}", b.name);
        }
        assert_eq!(builtin("/EXIT").map(|b| b.name), Some("quit"));
        assert_eq!(builtin("sv_maxclients").map(|b| b.name), Some("maxclients"));
        assert!(builtin("nothing").is_none());
        assert_eq!(distance("stauts", "status"), 2);
        assert_eq!(
            builtin("kick").unwrap().spec.usage("kick"),
            "kick <player> [reason...]"
        );
    }

    /// The console against a real server: settings change live, resources stop and start, and
    /// a resource's described command shows in the catalog.
    #[test]
    fn commands_change_a_running_server() {
        let root = std::env::temp_dir().join(format!("romevi-console-{}", std::process::id()));
        std::fs::create_dir_all(root.join("greeter")).unwrap();
        std::fs::create_dir_all(root.join("[extras]/waver")).unwrap();
        std::fs::write(root.join("[extras]/waver/manifest.lua"), "").unwrap();
        std::fs::write(root.join("greeter/manifest.lua"), "script 'server.lua'").unwrap();
        std::fs::write(
            root.join("greeter/server.lua"),
            "Command.Register('greet', function(player, args, raw, options) end, \
             { help = 'Say hello', params = { { name = 'player', type = 'player' } }, \
               options = { { name = 'loud' } } })",
        )
        .unwrap();
        let server = crate::Server::bind(crate::ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 8,
            key: String::new(),
        })
        .unwrap();
        server
            .set_resource_list(
                root.clone(),
                root.join("framework.sqlite"),
                vec!["greeter".into()],
            )
            .unwrap();
        server.set_slot_limit(16);
        let shared = Arc::clone(&server.shared);
        let wait = |what: &str, check: &dyn Fn() -> bool| {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !check() {
                assert!(std::time::Instant::now() < until, "{what}");
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        };
        let state = |name: &str| {
            shared
                .console
                .read()
                .unwrap()
                .resources
                .iter()
                .find(|r| r.name == name)
                .map(|r| r.state.clone())
        };
        wait("the catalog lists the resource", &|| {
            state("greeter") == Some(State::Running)
        });
        let catalog = shared.console.read().unwrap().clone();
        let greet = catalog.commands.iter().find(|c| c.name == "greet").unwrap();
        assert_eq!(
            greet.spec.as_ref().unwrap().usage("greet"),
            "greet <player> [--loud]"
        );
        assert_eq!(
            spec_of(&shared, "greet").unwrap().1.help.as_deref(),
            Some("Say hello")
        );

        // Completion: commands, a resource's options, levels, running resources.
        use reedline::{Completer, Hinter};
        let mut complete = editor::Complete(Arc::downgrade(&shared));
        let values = |c: &mut editor::Complete, line: &str| {
            c.complete(line, line.len())
                .suggestions()
                .iter()
                .map(|s| s.value.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(values(&mut complete, "ki"), ["kick"]);
        assert_eq!(values(&mut complete, "gr"), ["greet"]);
        assert_eq!(values(&mut complete, "greet --"), ["--loud"]);
        assert_eq!(values(&mut complete, "verbosity d"), ["debug", "default"]);
        assert_eq!(values(&mut complete, "stop g"), ["greeter"]);
        assert!(
            values(&mut complete, "start g").is_empty(),
            "it already runs"
        );
        assert_eq!(values(&mut complete, "verbosity info pl"), ["player"]);
        // Categories complete for the resource commands, with how many resources they hold.
        assert_eq!(values(&mut complete, "ensure ["), ["[extras]"]);
        assert_eq!(values(&mut complete, "start w"), ["waver"]);
        let mut hint = editor::Hint {
            shared: Arc::downgrade(&shared),
            accept: String::new(),
        };
        let history = reedline::FileBackedHistory::new(10).unwrap();
        assert_eq!(hint.handle("sta", 3, &history, false, ""), "rt <resource>");
        assert_eq!(hint.complete_hint(), "rt", "→ takes only the name");
        assert_eq!(
            hint.handle("kick ", 5, &history, false, ""),
            "<player> [reason...]"
        );

        assert!(matches!(execute(&shared, "maxclients 12"), Flow::Continue));
        assert_eq!(shared.capacity.load(Ordering::Acquire), 12);
        execute(&shared, "maxclients 99");
        assert_eq!(
            shared.capacity.load(Ordering::Acquire),
            12,
            "over the license's plan"
        );
        execute(&shared, "hostname My  test server");
        assert_eq!(shared.name(), "My test server");
        execute(&shared, "set greeting hello world");
        assert_eq!(shared.convars.read().unwrap()["greeting"], "hello world");
        // The shared world's settings take on the console what they take in server.cfg.
        for (name, _) in crate::config::WORLD_SETTINGS {
            execute(&shared, &format!("set {name} 1"));
            assert_eq!(shared.convars.read().unwrap()[*name], "1", "{name}");
            execute(&shared, &format!("set {name} 99999999999"));
            assert_eq!(shared.convars.read().unwrap()[*name], "1", "{name} refused");
            execute(&shared, &format!("unset {name}"));
        }
        execute(&shared, "set license_key nope");
        assert!(!shared.convars.read().unwrap().contains_key("license_key"));
        execute(&shared, "unset greeting");
        assert!(shared.convars.read().unwrap().is_empty());
        execute(&shared, "voice_radius 30");
        assert_eq!(shared.voice_radius(), Some(30.0));
        execute(&shared, "voice_radius 500");
        assert_eq!(shared.voice_radius(), Some(30.0));
        execute(&shared, "admin add someone-1");
        let member = |principal: &str| {
            shared
                .permissions
                .read()
                .unwrap()
                .member(&[principal.to_owned()], ace::ADMINS)
        };
        assert!(member("identifier.account:someone-1"));
        execute(&shared, "admin remove someone-1");
        assert!(!member("identifier.account:someone-1"));
        // ACEs and principals change live from the console.
        let allowed = |principal: &str, object: &str| {
            shared
                .permissions
                .read()
                .unwrap()
                .allowed(&[principal.to_owned()], object)
        };
        assert!(!allowed("resource.greeter", "command.add_ace"));
        execute(&shared, "add_ace resource.greeter command.add_ace allow");
        assert!(allowed("resource.greeter", "command.add_ace"));
        execute(&shared, "add_principal player.4 group.admin");
        assert!(
            allowed("player.4", "command.kick"),
            "group.admin may run commands"
        );
        execute(&shared, "remove_principal player.4 group.admin");
        assert!(!allowed("player.4", "command.kick"));
        execute(&shared, "add_ace group.admin command maybe");
        execute(&shared, "remove_ace resource.greeter command.add_ace allow");
        assert!(!allowed("resource.greeter", "command.add_ace"));
        assert_eq!(
            values(&mut complete, "add_ace group.admin command a"),
            ["allow"]
        );
        assert!(values(&mut complete, "add_principal x ").contains(&"group.admin".to_owned()));
        execute(&shared, "verbosity warn resource");
        assert_eq!(log::topic_levels(), [("resource", Level::Warn)]);
        execute(&shared, "verbosity default resource");
        assert!(log::topic_levels().is_empty());

        execute(&shared, "stop greeter");
        wait("stop stops it", &|| {
            state("greeter") == Some(State::Stopped)
        });
        execute(&shared, "start greeter");
        wait("start starts it", &|| {
            state("greeter") == Some(State::Running)
        });
        execute(&shared, "ensure [extras]");
        wait("a category starts what is inside", &|| {
            state("waver") == Some(State::Running)
        });
        // exec runs a .cfg file's lines, nested files too, and stays in server.cfg's folder.
        server.set_config_directory(root.clone());
        std::fs::write(
            root.join("live.cfg"),
            "# settings, changed live\nset motd \"hello world\" // a comment\n\
             add_ace group.mod command.kick allow\nendpoint_add_tcp \"0.0.0.0:1\"\nexec more.cfg\n",
        )
        .unwrap();
        std::fs::write(root.join("more.cfg"), "add_principal player.7 group.mod\n").unwrap();
        std::fs::write(root.join("loop.cfg"), "exec loop.cfg\n").unwrap();
        assert!(matches!(execute(&shared, "exec live.cfg"), Flow::Continue));
        assert_eq!(shared.convars.read().unwrap()["motd"], "hello world");
        assert!(allowed("player.7", "command.kick"));
        execute(&shared, "exec loop.cfg");
        let outside = root.with_file_name(format!("romevi-outside-{}.cfg", std::process::id()));
        std::fs::write(&outside, "set escaped yes\n").unwrap();
        execute(
            &shared,
            &format!("exec ../{}", outside.file_name().unwrap().to_str().unwrap()),
        );
        std::fs::remove_file(&outside).unwrap();
        assert!(!shared.convars.read().unwrap().contains_key("escaped"));
        execute(&shared, "exec missing.cfg");
        assert!(matches!(execute(&shared, "exit"), Flow::Quit));
        assert!(
            server
                .handle()
                .stop_resources(std::time::Duration::from_secs(3))
        );
        assert_eq!(state("greeter"), Some(State::Stopped));
        drop(server);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn secrets_are_not_shown() {
        assert_eq!(shown("mysql_connection_string", "x"), "•••••• (hidden)");
        assert_eq!(shown("api_KEY", "x"), "•••••• (hidden)");
        assert_eq!(shown("greeting", "hi"), "hi");
    }
}
