// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Commands about resources (the rest are run by the resource worker).
use super::super::paint::{DIM, GREEN, RED, paint, say};
use crate::{
    app::{Hub, catalog::State},
    config::{Command, Param, Runs, Table, When},
};
use romevi_script::ParamKind;

/// Where `help` lists these.
const GROUP: &str = "Resources";

/// The commands of this group.
pub(super) const TABLE: Table = Table {
    defined_in: file!(),
    commands: &[
        Command {
            name: "resources",
            aliases: &["res"],
            group: GROUP,
            help: "Every resource, running or not",
            params: &[],
            when: When::Console,
            runs: Runs::Here,
        },
        Command {
            name: "start",
            aliases: &[],
            group: GROUP,
            help: "Start a resource, or every resource in a [category], from its files",
            params: &[Param::new(
                "resource",
                ParamKind::Resource,
                false,
                "Its folder's name, or a [category]",
            )],
            when: When::Live,
            runs: Runs::Resources,
        },
        Command {
            name: "stop",
            aliases: &[],
            group: GROUP,
            help: "Stop a resource, or every resource in a [category]",
            params: &[Param::new(
                "resource",
                ParamKind::Resource,
                false,
                "A running resource, or a [category]",
            )],
            when: When::Console,
            runs: Runs::Resources,
        },
        Command {
            name: "restart",
            aliases: &[],
            group: GROUP,
            help: "Stop a resource (or a [category]) and start it again from its files",
            params: &[Param::new(
                "resource",
                ParamKind::Resource,
                false,
                "A running resource, or a [category]",
            )],
            when: When::Console,
            runs: Runs::Resources,
        },
        Command {
            name: "ensure",
            aliases: &[],
            group: GROUP,
            help: "Start a resource (or a [category]), or restart it when it runs",
            params: &[Param::new(
                "resource",
                ParamKind::Resource,
                false,
                "Its folder's name, or a [category]",
            )],
            when: When::Live,
            runs: Runs::Resources,
        },
        Command {
            name: "refresh",
            aliases: &[],
            group: GROUP,
            help: "Restart every resource from its files",
            params: &[],
            when: When::Console,
            runs: Runs::Resources,
        },
    ],
};

pub(super) fn resources(shared: &Hub) {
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
