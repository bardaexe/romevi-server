// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Commands about the server itself: help, status, the log, quitting, applying a file.
use super::super::{
    exec::spec_of,
    paint::{DIM, GREEN, RED, YELLOW, done, fail, heading, paint, say},
};
use super::{builtin, builtins};
use crate::{
    app::{
        Hub,
        catalog::State,
        restart::{Asker, RESTART_SERVER},
    },
    config::{Command, Param, Runs, Table},
    log::{self, Level},
};
use romevi_script::ParamKind;
use std::{sync::atomic::Ordering, time::Instant};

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
            runs: Runs::Here,
        },
        Command {
            name: "status",
            aliases: &[],
            group: GROUP,
            help: "The server at a glance: name, address, server key, connections, players, bytes by lane, resources",
            params: &[],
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
            runs: Runs::Here,
        },
        Command {
            name: "clear",
            aliases: &["cls"],
            group: GROUP,
            help: "Clear the screen",
            params: &[],
            runs: Runs::Here,
        },
        Command {
            name: "quit",
            aliases: &["exit", "shutdown"],
            group: GROUP,
            help: "Stop the resources, tell the portal, and close the server",
            params: &[],
            runs: Runs::Here,
        },
        Command {
            name: RESTART_SERVER,
            aliases: &[],
            group: GROUP,
            help: "Stop the resources, close the server and start it again at once; players get no notice",
            params: &[],
            runs: Runs::Here,
        },
        Command {
            name: "exec",
            aliases: &[],
            group: GROUP,
            help: "Apply a .toml file of the server's folder now",
            params: &[Param::new(
                "file",
                ParamKind::String,
                false,
                "A file beside server.toml, such as permissions.toml",
            )],
            runs: Runs::Here,
        },
    ],
};

/// The width of the name column when one command is explained.
const NAME_COLUMN: usize = 12;
/// The width of the usage column in the list of commands.
const USAGE_COLUMN: usize = 34;

/// `restart_server` typed on the console.
pub(super) fn restart_server(shared: &Hub) {
    match shared.restart_program(Asker::Console, Instant::now()) {
        Ok(()) => done("restarting: the resources stop, then the server starts again"),
        Err(why) => fail(&why),
    }
}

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

/// A share as a percentage: this many parts in the whole.
const PERCENT: f64 = 100.0;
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
    say_syncs(shared, seats.playing);
    say_threads(shared);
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
    say(&format!("  anti-cheat  {}", shared.guard.describe()));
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

/// How busy the threads everything goes through are: each in percent of one processor core,
/// over the last second. One near 100 % is what holds the server back.
fn say_threads(shared: &Hub) {
    let now = std::time::Instant::now();
    let load = &shared.load;
    let shares = [
        ("transport", shared.endpoint.work()),
        ("scripts", &load.scripts),
        ("requests", &load.requests),
    ]
    .map(|(name, work)| format!("{name} {:.0} %", work.share(now) * PERCENT));
    say(&format!("  threads     {} of a core", shares.join(" · ")));
    say_lanes(shared);
}

/// The lanes that answer the players: how many are at work of those there are, how busy each is
/// in percent of one core, and the views left out because a lane was behind.
fn say_lanes(shared: &Hub) {
    let lanes = shared.endpoint.lanes();
    let awake: Vec<String> = lanes
        .iter()
        .filter(|lane| lane.connections > 0)
        .map(|lane| format!("{:.0} %", lane.share * PERCENT))
        .collect();
    let left_out = match shared.load.superseded.load(Ordering::Relaxed) {
        0 => String::new(),
        views => format!(" · {views} views left out, a newer one was due"),
    };
    say(&format!(
        "  lanes       {} of {} at work{}{}{left_out}",
        awake.len(),
        lanes.len(),
        if awake.is_empty() { "" } else { ": " },
        awake.join(" · ")
    ));
}

/// How long a sync takes on average, how much it carries and how many each player gets a second
/// now, once there was one.
fn say_syncs(shared: &Hub, playing: usize) {
    let [syncs, nanos, held, received, sent] = shared.load.read();
    if let (Some(each), Some(locked), Some(into), Some(out)) = (
        nanos.checked_div(syncs),
        held.checked_div(syncs),
        received.checked_div(syncs),
        sent.checked_div(syncs),
    ) {
        say(&format!(
            "  syncs       {syncs} answered · {} µs each, {} µs under the world's lock · {into} B in, {out} B out each{}",
            each / NANOS_PER_MICRO,
            locked / NANOS_PER_MICRO,
            pace(shared, playing)
        ));
    }
}

/// How many syncs a second each of `playing` players is answered now; nothing without players.
fn pace(shared: &Hub, playing: usize) -> String {
    if playing == 0 {
        return String::new();
    }
    let now = shared.load.answered.per_second(std::time::Instant::now());
    format!(" · {:.1} a second per player", now / playing as f64)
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

/// `set verbosity`, with or without a level.
pub(super) fn set_verbosity(value: Option<&str>) {
    verbosity(value.as_slice());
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
            let Some(level) = Level::parse(level) else {
                return fail(&format!("a level is {}", Level::NAMES.join(", ")));
            };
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
