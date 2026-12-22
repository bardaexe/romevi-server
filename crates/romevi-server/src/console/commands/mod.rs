// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's own console commands: one table per group, each command declared once as a
//! [`Command`] (the server.cfg commands among them are the same entries), and running one.
use super::{
    Flow,
    paint::{done, fail},
};
use crate::{
    app::Hub,
    config::{Command, Registry, Runs, When, registry::START},
    log,
};
use romevi_script::CommandSpec;
use std::sync::{Arc, OnceLock};

mod permissions;
mod players;
mod reach;
mod resources;
mod server;
mod settings;
mod traffic;
mod visibility;
mod world_events;

use permissions::{list_aces, list_principals, permission, test_ace};
use players::{admin, admins, flight_record, players};
use resources::resources;
use server::{exec, help, status, verbosity};
pub(super) use settings::setting_names;
#[cfg(test)]
pub(super) use settings::shown;
use settings::{hostname, set, slots, unset};

/// Every command and every setting of the server: the one table, which the reader of
/// server.cfg, the console, the script host and the reference read.
pub static REGISTRY: Registry = Registry {
    commands: &[
        server::TABLE,
        players::TABLE,
        permissions::TABLE,
        resources::TABLE,
        reach::TABLE,
        settings::TABLE,
        visibility::TABLE,
        world_events::TABLE,
        START,
    ],
    settings: crate::app::SETTINGS,
};

/// A console command of the server's own, as the console uses it.
pub(crate) struct Builtin {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub group: &'static str,
    pub spec: CommandSpec,
    /// Run by the resource worker (resources and moderation), not here.
    pub forward: bool,
}

impl From<&'static Command> for Builtin {
    fn from(command: &'static Command) -> Self {
        Self {
            name: command.name,
            aliases: command.aliases,
            group: command.group,
            spec: command.spec(),
            forward: command.runs == Runs::Resources,
        }
    }
}

/// The commands the console takes, group by group (the server.cfg lines read at start only are
/// not among them).
pub(crate) fn builtins() -> &'static [Builtin] {
    static LIST: OnceLock<Vec<Builtin>> = OnceLock::new();
    LIST.get_or_init(|| {
        REGISTRY
            .commands()
            .filter(|command| command.when != When::Start)
            .map(Builtin::from)
            .collect()
    })
}

pub(crate) fn builtin(name: &str) -> Option<&'static Builtin> {
    let name = name.trim_start_matches('/');
    builtins().iter().find(|b| {
        b.name.eq_ignore_ascii_case(name) || b.aliases.iter().any(|a| a.eq_ignore_ascii_case(name))
    })
}

pub(super) fn run(shared: &Arc<Hub>, name: &str, args: &[&str]) -> Flow {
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
        "flightrecord" => flight_record(shared, args.first().copied()),
        "admin" => admin(shared, args[0], args[1]),
        "exec" => return exec(shared, args[0]),
        "add_ace" | "remove_ace" | "add_principal" | "remove_principal" => {
            permission(shared, &format!("{name} {}", args.join(" ")))
        }
        "list_aces" => list_aces(shared),
        "list_principals" => list_principals(shared),
        "test_ace" => test_ace(shared, args[0], args[1]),
        "money" => match crate::app::money::command(shared, args, "the console") {
            Ok(text) => done(&text),
            Err(why) => fail(&why),
        },
        "skin_clear" => match crate::app::looks::command(shared, args) {
            Ok(text) => done(&text),
            Err(why) => fail(&why),
        },
        "resources" => resources(shared),
        "reach" => reach::reach(shared),
        "sv_hostname" => hostname(shared, &args.join(" ")),
        "sv_maxclients" => slots(shared, args.first().copied()),
        "add_world_event_free_zone" => world_events::add_zone(shared, args),
        "remove_world_event_free_zone" => world_events::remove_zone(shared, args[0]),
        "set" => set(
            shared,
            args.first().copied(),
            &args.get(1..).unwrap_or_default().join(" "),
        ),
        "unset" => unset(shared, args[0]),
        "occluder" => visibility::occluder(shared, args),
        "occluder_remove" => visibility::occluder_remove(shared, args[0]),
        "visibility" => visibility::visibility(shared, args),
        _ => fail("that command is not available here"),
    }
    Flow::Continue
}
