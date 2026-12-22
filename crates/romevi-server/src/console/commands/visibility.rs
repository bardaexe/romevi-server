// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Visibility: the occluder boxes of server.cfg and the console, what sight costs and finds,
//! and why one player is shown another or not.
use super::super::paint::{done, fail, say};
use crate::{
    app::Hub,
    config::{Command, Param, Runs, Table, When},
};
use romevi_script::ParamKind;

/// Where `help` lists these.
const GROUP: &str = "Visibility";

/// The commands of this group.
pub(super) const TABLE: Table = Table {
    defined_in: file!(),
    commands: &[
        Command {
            name: "occluder",
            aliases: &[],
            group: GROUP,
            help: "A box that blocks sight and cover, in every bucket; the same name replaces it",
            params: &[
                Param::new("name", ParamKind::String, false, "The box's name"),
                Param::new("x", ParamKind::Number, false, "Its centre"),
                Param::new("y", ParamKind::Number, false, "Its centre"),
                Param::new("z", ParamKind::Number, false, "Its centre"),
                Param::new(
                    "sizeX",
                    ParamKind::Number,
                    false,
                    "Its full side, in metres",
                ),
                Param::new(
                    "sizeY",
                    ParamKind::Number,
                    false,
                    "Its full side, in metres",
                ),
                Param::new("sizeZ", ParamKind::Number, false, "Its height, in metres"),
                Param::new(
                    "heading",
                    ParamKind::Number,
                    true,
                    "Degrees about the up axis",
                ),
            ],
            when: When::Live,
            runs: Runs::Here,
        },
        Command {
            name: "occluder_remove",
            aliases: &[],
            group: GROUP,
            help: "Take a box of server.cfg or the console away",
            params: &[Param::new(
                "name",
                ParamKind::String,
                false,
                "The box's name",
            )],
            when: When::Live,
            runs: Runs::Here,
        },
        Command {
            name: "visibility",
            aliases: &[],
            group: GROUP,
            help: "What hides what: boxes, pairs shown and hidden, rays, cover; `visibility why <viewer> <target>` says why",
            params: &[
                Param::choice("why", &["why"], true, "Why one player is shown another"),
                Param::new("viewer", ParamKind::Player, true, "The player who looks"),
                Param::new(
                    "target",
                    ParamKind::Integer,
                    true,
                    "A player's or an entity's id",
                ),
            ],
            when: When::Console,
            runs: Runs::Here,
        },
    ],
};

/// `occluder <name> <x> <y> <z> <sizeX> <sizeY> <sizeZ> [heading]`.
pub(super) fn occluder(shared: &Hub, args: &[&str]) {
    match crate::config::occluder::parse(args).and_then(|line| shared.name_occluder(&line)) {
        Ok(()) => done(&format!("occluder {} is up", args[0])),
        Err(why) => fail(&why),
    }
}

/// `occluder_remove <name>`.
pub(super) fn occluder_remove(shared: &Hub, name: &str) {
    if shared.unname_occluder(name) {
        done(&format!("occluder {name} is gone"));
    } else {
        fail(&format!("there is no occluder {name}"));
    }
}

/// `visibility`, or `visibility why <viewer> <target>`.
pub(super) fn visibility(shared: &Hub, args: &[&str]) {
    match args {
        [] => {
            for line in shared.visibility_lines() {
                say(&format!("  {line}"));
            }
        }
        ["why", viewer, target] => match (viewer.parse::<u64>(), target.parse::<u64>()) {
            (Ok(viewer), Ok(target)) => {
                say(&format!("  {}", shared.visibility_why(viewer, target)))
            }
            _ => fail("usage: visibility why <viewer> <target>"),
        },
        _ => fail("usage: visibility, or visibility why <viewer> <target>"),
    }
}
