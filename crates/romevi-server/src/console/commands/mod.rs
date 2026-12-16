// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's own console commands, and running one.
use super::{
    Flow,
    paint::{done, fail},
};
use crate::{app::Hub, log};
use romevi_script::{CommandOption, CommandParam, CommandSpec, ParamKind};
use std::sync::{Arc, OnceLock};

mod permissions;
mod players;
mod resources;
mod server;
mod settings;

use permissions::{list_aces, list_principals, permission, test_ace};
use players::{admin, admins, players};
use resources::resources;
pub(crate) use server::START_ONLY;
use server::{exec, help, status, verbosity};
pub(crate) use settings::RESTART_SETTINGS;
#[cfg(test)]
pub(super) use settings::shown;
use settings::{hostname, set, slots, unset, voice};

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
