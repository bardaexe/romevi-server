// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Commands about the server itself: help, status, the log, quitting, running a file.
use super::super::{
    Flow,
    exec::{execute, spec_of},
    paint::{DIM, GREEN, RED, YELLOW, done, fail, heading, paint, say},
};
use super::{REGISTRY, builtin, builtins};
use crate::{
    app::{Hub, catalog::State},
    config::{Command, MAX_DEPTH, MAX_FILE, Param, Runs, Table, When},
    log::{self, Level},
};
use romevi_script::ParamKind;
use std::{
    path::Path,
    sync::{Arc, atomic::Ordering},
};

/// Where `help` lists these.
const GROUP: &str = "Server";
/// The width of the topic column in `verbosity`.
const TOPIC_COLUMN: usize = 10;

/// The commands of this group.
pub(super) const TABLE: Table = Table {
    defined_in: file!(),
    commands: &[
        Command {
            name: "help",
            aliases: &["?"],
            group: GROUP,
            help: "List commands, or explain one",
            params: &[Param::new(
                "command",
                ParamKind::String,
                true,
                "A command to explain",
            )],
            when: When::Console,
            runs: Runs::Here,
        },
        Command {
            name: "status",
            aliases: &[],
            group: GROUP,
            help: "The server at a glance: name, address, server key, connections, players, bytes by lane, resources",
            params: &[],
            when: When::Console,
            runs: Runs::Here,
        },
        Command {
            name: "verbosity",
            aliases: &["loglevel"],
            group: GROUP,
            help: "How much the log shows, overall or for one topic",
            params: &[
                Param::choice(
                    "level",
                    &["error", "warn", "info", "debug", "trace", "default"],
                    true,
                    "error, warn, info (the default), debug or trace",
                ),
                Param::new(
                    "topic",
                    ParamKind::String,
                    true,
                    "Only this topic (player, resource, script, hook, event...)",
                ),
            ],
            when: When::Console,
            runs: Runs::Here,
        },
        Command {
            name: "clear",
            aliases: &["cls"],
            group: GROUP,
            help: "Clear the screen",
            params: &[],
            when: When::Console,
            runs: Runs::Here,
        },
        Command {
            name: "quit",
            aliases: &["exit", "shutdown"],
            group: GROUP,
            help: "Stop the resources, tell the portal, and close the server",
            params: &[],
            when: When::Console,
            runs: Runs::Here,
        },
        Command {
            name: "exec",
            aliases: &[],
            group: GROUP,
            help: "Run a .cfg file's lines as console commands",
            params: &[Param::new(
                "file",
                ParamKind::String,
                false,
                "A file in server.cfg's folder, such as permissions.cfg",
            )],
            when: When::Live,
            runs: Runs::Here,
        },
    ],
};

/// The width of the name column when one command is explained.
const NAME_COLUMN: usize = 12;
/// The width of the usage column in the list of commands.
const USAGE_COLUMN: usize = 34;

pub(super) fn help(shared: &Hub, about: Option<&str>) {
    match about {
        Some(name) => explain(shared, name),
        None => {
            list_builtins();
            list_resource_commands(shared);
            say(&paint(
                DIM,
                "\nTab completes, → accepts a hint, ↑ goes back through history. help <command> explains one.",
            ));
        }
    }
}

/// `help <command>`: its usage, help, parameters and options.
fn explain(shared: &Hub, name: &str) {
    let Some((name, spec)) = spec_of(shared, name) else {
        fail(&format!("there is no command {name}"));
        return;
    };
    heading(&spec.usage(&name));
    if let Some(text) = &spec.help {
        say(&format!("  {text}"));
    }
    for param in &spec.params {
        let extra = if param.choices.is_empty() {
            String::new()
        } else {
            format!(" ({})", param.choices.join(", "))
        };
        say(&format!(
            "  {}  {}{extra}",
            paint(YELLOW, &format!("{:<NAME_COLUMN$}", param.name)),
            param.help.as_deref().unwrap_or("")
        ));
    }
    for option in &spec.options {
        let flag = match &option.value {
            Some(value) => format!("--{} <{value}>", option.name),
            None => format!("--{}", option.name),
        };
        say(&format!(
            "  {}  {}",
            paint(YELLOW, &format!("{flag:<NAME_COLUMN$}")),
            option.help.as_deref().unwrap_or("")
        ));
    }
    if name == "verbosity" {
        explain_levels();
    }
}

/// The levels and topics `verbosity` takes.
fn explain_levels() {
    for level in Level::ALL {
        say(&format!(
            "  {}  {}",
            paint(DIM, &format!("{:<NAME_COLUMN$}", level.name())),
            level.describe()
        ));
    }
    say(&paint(
        DIM,
        &format!(
            "  topics: {}",
            log::TOPICS.map(|(topic, _)| topic).join(", ")
        ),
    ));
}

/// The server's own commands, group by group.
fn list_builtins() {
    let mut group = "";
    for command in builtins() {
        if command.group != group {
            group = command.group;
            heading(&format!("\n{group}"));
        }
        let usage = command.spec.usage(command.name);
        say(&format!(
            "  {}  {}",
            paint(GREEN, &format!("{usage:<USAGE_COLUMN$}")),
            paint(DIM, command.spec.help.as_deref().unwrap_or(""))
        ));
    }
}

/// The commands resources registered, each with its resource.
fn list_resource_commands(shared: &Hub) {
    let catalog = shared
        .console
        .read()
        .map(|catalog| catalog.commands.clone())
        .unwrap_or_default();
    let theirs: Vec<_> = catalog
        .iter()
        .filter(|command| builtin(&command.name).is_none())
        .collect();
    if theirs.is_empty() {
        return;
    }
    heading("\nFrom resources");
    for command in theirs {
        let usage = command
            .spec
            .as_ref()
            .map_or_else(|| command.name.clone(), |spec| spec.usage(&command.name));
        let help = command
            .spec
            .as_ref()
            .and_then(|spec| spec.help.clone())
            .unwrap_or_default();
        let admin = if command.restricted { " · admins" } else { "" };
        say(&format!(
            "  {}  {}",
            paint(GREEN, &format!("{usage:<USAGE_COLUMN$}")),
            paint(DIM, &format!("{help} ({}{admin})", command.resource))
        ));
    }
}

/// Nanoseconds in a microsecond.
const NANOS_PER_MICRO: u64 = 1000;
/// Seconds in an hour.
const SECONDS_PER_HOUR: u64 = 3600;
/// Seconds in a minute.
const SECONDS_PER_MINUTE: u64 = 60;
/// The most open buckets `status` names one by one.
const BUCKETS_SHOWN: usize = 8;

/// The seats and buckets `status` shows.
struct Seats {
    playing: usize,
    reconnecting: usize,
    /// The routing buckets other than 0, with how many players each has.
    buckets: Vec<(u32, usize)>,
}

pub(super) fn status(shared: &Hub) {
    let seats = seats(shared);
    heading(&shared.name());
    say(&format!("  address     UDP {}", shared.address));
    say(&format!("  reach       {}", shared.reach_line()));
    say(&format!("  server key  {}", shared.server_key));
    say(&format!(
        "  connections {} (games, launchers and looks at the server)",
        shared.endpoint.connections()
    ));
    let connecting = shared.connecting();
    say(&format!(
        "  players     {}/{} (the license allows {}){}{}",
        seats.playing,
        shared.capacity.load(Ordering::Acquire),
        shared.slot_limit.load(Ordering::Acquire),
        if seats.reconnecting > 0 {
            format!(" · {} reconnecting", seats.reconnecting)
        } else {
            String::new()
        },
        if connecting > 0 {
            format!(" · {connecting} connecting")
        } else {
            String::new()
        }
    ));
    say_syncs(shared);
    let up = shared.started.elapsed().as_secs();
    for line in super::traffic::traffic_lines(shared, up) {
        say(&line);
    }
    say_buckets(&seats.buckets);
    say_resources(shared);
    say_events(shared);
    say(&format!(
        "  voice       {}",
        shared
            .voice_radius()
            .map_or("off".to_owned(), |radius| format!("{radius} m"))
    ));
    say(&format!(
        "  up for      {}h {:02}m {:02}s",
        up / SECONDS_PER_HOUR,
        up % SECONDS_PER_HOUR / SECONDS_PER_MINUTE,
        up % SECONDS_PER_MINUTE
    ));
    say(&format!("  verbosity   {}", log::level().name()));
}

/// The players playing and reconnecting, and the open buckets.
fn seats(shared: &Hub) -> Seats {
    let lobby = shared.lobby.lock().unwrap_or_else(|e| e.into_inner());
    let playing = lobby
        .seats
        .values()
        .filter(|seat| seat.left.is_none() && seat.connection != 0)
        .count();
    let buckets = lobby
        .entities
        .routing
        .open_buckets()
        .into_iter()
        .filter(|bucket| *bucket != 0)
        .map(|bucket| {
            let inside = lobby
                .players
                .keys()
                .filter(|id| lobby.entities.routing.bucket_of(**id) == bucket)
                .count();
            (bucket, inside)
        })
        .collect();
    Seats {
        playing,
        reconnecting: lobby.seats.len() - playing,
        buckets,
    }
}

/// How long a sync takes on average and how much it carries, once there was one.
fn say_syncs(shared: &Hub) {
    let [syncs, nanos, held, received, sent] = shared.load.read();
    if let (Some(each), Some(locked), Some(into), Some(out)) = (
        nanos.checked_div(syncs),
        held.checked_div(syncs),
        received.checked_div(syncs),
        sent.checked_div(syncs),
    ) {
        say(&format!(
            "  syncs       {syncs} answered · {} µs each, {} µs under the world's lock · {into} B in, {out} B out each",
            each / NANOS_PER_MICRO,
            locked / NANOS_PER_MICRO
        ));
    }
}

/// The open buckets besides 0, the first few by name.
fn say_buckets(buckets: &[(u32, usize)]) {
    if buckets.is_empty() {
        return;
    }
    let mut listed: Vec<String> = buckets
        .iter()
        .take(BUCKETS_SHOWN)
        .map(|(bucket, inside)| format!("{bucket} ({inside})"))
        .collect();
    if buckets.len() > BUCKETS_SHOWN {
        listed.push(format!("{} more", buckets.len() - BUCKETS_SHOWN));
    }
    say(&format!(
        "  buckets     {} open besides 0 · {}",
        buckets.len(),
        listed.join(", ")
    ));
}

/// The game's own street events: what runs, what was refused, who cannot host.
fn say_events(shared: &Hub) {
    for (index, line) in shared.event_lines().iter().enumerate() {
        let title = if index == 0 { "events" } else { "" };
        say(&format!("  {title:<11} {line}"));
    }
}

/// How many resources run and how many failed.
fn say_resources(shared: &Hub) {
    let catalog = shared
        .console
        .read()
        .map(|catalog| catalog.resources.clone())
        .unwrap_or_default();
    let running = catalog
        .iter()
        .filter(|resource| resource.state == State::Running)
        .count();
    let failed = catalog
        .iter()
        .filter(|resource| matches!(resource.state, State::Failed(_)))
        .count();
    say(&format!(
        "  resources   {running} running{}",
        if failed > 0 {
            paint(RED, &format!(" · {failed} failed"))
        } else {
            String::new()
        }
    ));
}

pub(super) fn verbosity(args: &[&str]) {
    match args {
        [] => {
            say(&format!(
                "Overall: {} ({})",
                paint(GREEN, log::level().name()),
                log::level().describe()
            ));
            for (topic, level) in log::topic_levels() {
                say(&format!("  {topic:<TOPIC_COLUMN$} {}", level.name()));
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

thread_local! {
    /// How deep `exec` runs files that `exec` others: a file cannot run itself forever.
    static EXEC_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// `exec file.cfg`: each line of a file in server.cfg's folder, as if typed here. Settings
/// change live; ensure, add_ace and the rest work as on the console.
pub(super) fn exec(shared: &Arc<Hub>, file: &str) -> Flow {
    let Some(directory) = shared.config_directory.get() else {
        fail("this server has no server.cfg folder to read files from");
        return Flow::Continue;
    };
    let text = match read(directory, file) {
        Ok(text) => text,
        Err(why) => {
            fail(&why);
            return Flow::Continue;
        }
    };
    if EXEC_DEPTH.get() >= MAX_DEPTH {
        fail(&format!(
            "{file}: exec goes more than {MAX_DEPTH} files deep (does a file exec itself?)"
        ));
        return Flow::Continue;
    }
    EXEC_DEPTH.set(EXEC_DEPTH.get() + 1);
    let (ran, flow) = run_lines(shared, file, &text);
    EXEC_DEPTH.set(EXEC_DEPTH.get() - 1);
    info!(
        "setting",
        "ran {file} ({ran} line{})",
        if ran == 1 { "" } else { "s" }
    );
    flow
}

/// The text of `file` in server.cfg's folder `directory`, or why it cannot be run.
fn read(directory: &Path, file: &str) -> Result<String, String> {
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
        > MAX_FILE
    {
        return Err(format!("{file} is over 64 KiB"));
    }
    std::fs::read_to_string(&path).map_err(|e| format!("{file} could not be read: {e}"))
}

/// Runs each line of `text` (from `file`) as a console command; the server.cfg lines read at
/// start only are refused. How many ran, and whether one was `quit`.
fn run_lines(shared: &Arc<Hub>, file: &str, text: &str) -> (usize, Flow) {
    let mut ran = 0;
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
        if REGISTRY
            .server_cfg_command(first)
            .is_some_and(|command| command.when == When::Start)
        {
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
            return (ran, Flow::Quit);
        }
    }
    (ran, Flow::Continue)
}
