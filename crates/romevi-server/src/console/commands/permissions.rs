// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Commands about permissions: ACEs and principals, until the server restarts.
use super::super::paint::{DIM, GREEN, RED, done, fail, paint, say};
use super::{OPEN_TO_ADMINS, builtin};
use crate::{
    app::Hub,
    config::{self, Command, Param, Runs, Table},
};
use romevi_script::{ParamKind, ace};

/// Where `help` lists these.
const GROUP: &str = "Permissions";
/// The width of the principal column in the lists.
const PRINCIPAL_COLUMN: usize = 36;
/// The width of the object column in the list of ACEs.
const OBJECT_COLUMN: usize = 28;

/// The commands of this group.
pub(super) const TABLE: Table = Table {
    defined_in: file!(),
    commands: &[
        Command {
            name: "add_ace",
            aliases: &[],
            group: GROUP,
            help: "Allow or deny a principal an object (until restart)",
            params: &[
                Param::new(
                    "principal",
                    ParamKind::String,
                    false,
                    "group.admin, identifier.account:<id>, resource.<name>, player.<id>",
                ),
                Param::new(
                    "object",
                    ParamKind::String,
                    false,
                    "command, command.kick, ...",
                ),
                Param::choice("decision", &["allow", "deny"], false, "allow or deny"),
            ],
            runs: Runs::Here,
        },
        Command {
            name: "remove_ace",
            aliases: &[],
            group: GROUP,
            help: "Remove an ACE added before",
            params: &[
                Param::new("principal", ParamKind::String, false, "As it was added"),
                Param::new("object", ParamKind::String, false, "As it was added"),
                Param::choice("decision", &["allow", "deny"], false, "allow or deny"),
            ],
            runs: Runs::Here,
        },
        Command {
            name: "add_principal",
            aliases: &[],
            group: GROUP,
            help: "Make a principal inherit another's ACEs (until restart)",
            params: &[
                Param::new(
                    "principal",
                    ParamKind::String,
                    false,
                    "identifier.account:<id>, player.<id>, group.<name>...",
                ),
                Param::new(
                    "parent",
                    ParamKind::String,
                    false,
                    "The group it joins: group.admin",
                ),
            ],
            runs: Runs::Here,
        },
        Command {
            name: "remove_principal",
            aliases: &[],
            group: GROUP,
            help: "Stop a principal inheriting from another",
            params: &[
                Param::new("principal", ParamKind::String, false, "As it was added"),
                Param::new("parent", ParamKind::String, false, "As it was added"),
            ],
            runs: Runs::Here,
        },
        Command {
            name: "list_aces",
            aliases: &[],
            group: GROUP,
            help: "Every ACE: principal, object, allow or deny",
            params: &[],
            runs: Runs::Here,
        },
        Command {
            name: "list_principals",
            aliases: &[],
            group: GROUP,
            help: "Which principal inherits from which",
            params: &[],
            runs: Runs::Here,
        },
        Command {
            name: "test_ace",
            aliases: &[],
            group: GROUP,
            help: "Whether a principal is allowed an object, and why",
            params: &[
                Param::new(
                    "principal",
                    ParamKind::String,
                    false,
                    "identifier.account:<id>, ...",
                ),
                Param::new("object", ParamKind::String, false, "command.kick, ..."),
            ],
            runs: Runs::Here,
        },
    ],
};

/// `add_ace`, `remove_ace`, `add_principal`, `remove_principal`: until the server restarts.
pub(super) fn permission(shared: &Hub, line: &str) {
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
                "{what} (until the server restarts; to keep it, {})",
                config::to_keep(&change)
            ));
        }
        Err(why) => fail(&why),
    }
}

pub(super) fn list_aces(shared: &Hub) {
    let permissions = shared.permissions.read().unwrap_or_else(|e| e.into_inner());
    for ace in permissions.aces() {
        let decision = if ace.allow {
            paint(GREEN, "allow")
        } else {
            paint(RED, "deny")
        };
        say(&format!(
            "  {:<PRINCIPAL_COLUMN$} {:<OBJECT_COLUMN$} {decision}",
            ace.principal, ace.object
        ));
    }
}

pub(super) fn list_principals(shared: &Hub) {
    let permissions = shared.permissions.read().unwrap_or_else(|e| e.into_inner());
    if let Some(owner) = permissions.owner() {
        say(&format!(
            "  {:<PRINCIPAL_COLUMN$} {}  {}",
            format!("identifier.account:{owner}"),
            ace::ADMINS,
            paint(DIM, "owner (from the license)")
        ));
    }
    let mut any = permissions.owner().is_some();
    for (child, parent) in permissions.links() {
        say(&format!("  {child:<PRINCIPAL_COLUMN$} {parent}"));
        any = true;
    }
    if !any {
        say(&paint(
            DIM,
            "  None. add_principal <principal> <parent> adds one (add_principal identifier.account:<id> group.admin).",
        ));
    }
}

pub(super) fn test_ace(shared: &Hub, principal: &str, object: &str) {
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
        Some(true) => {
            done(&format!("{principal} is allowed {object} (as {through})"));
            let own = object.strip_prefix("command.").and_then(builtin);
            let open = own.is_none_or(|own| OPEN_TO_ADMINS.contains(&own.name));
            if !open && !permissions.granted(&principals, object) {
                say(&format!(
                    "from the game a player needs {object} itself; `command` does not cover it there"
                ));
            }
        }
        Some(false) => fail(&format!("{principal} is denied {object} (as {through})")),
        None => fail(&format!(
            "{principal} is not allowed {object}: no ACE mentions it (as {through})"
        )),
    }
}
