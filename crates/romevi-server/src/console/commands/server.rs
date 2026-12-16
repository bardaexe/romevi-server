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
            help: "The server at a glance: name, address, server key, connections, players, resources",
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

pub(super) fn help(shared: &Hub, about: Option<&str>) {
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

pub(super) fn status(shared: &Hub) {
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

pub(super) fn verbosity(args: &[&str]) {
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
