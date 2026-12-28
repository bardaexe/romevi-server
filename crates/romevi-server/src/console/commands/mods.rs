// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `mods`, `mod_update`, `mod_back` and `mods_apply`: the server's mods, and the owner's word on
//! their versions.
use std::sync::Arc;

use super::super::paint::{fail, say};
use crate::{
    app::Hub,
    config::{Command, Param, Runs, Table},
    mods::Set,
};
use romevi_script::ParamKind;

/// Where `help` lists these.
const GROUP: &str = "Mods";
/// `mod_update`'s word for every mod.
const ALL: &str = "all";
/// `mods_apply`'s word for changing them under the players.
const NOW: &str = "now";
/// The digits of a hash shown.
const SHORT: usize = 12;

/// The commands of this group.
pub(super) const TABLE: Table = Table {
    defined_in: file!(),
    commands: &[
        Command {
            name: "mods",
            aliases: &[],
            group: GROUP,
            help: "The server's mods: version, creator, whether it is a program, who hands it out, and newer versions found",
            params: &[],
            runs: Runs::Here,
        },
        Command {
            name: "mod_update",
            aliases: &[],
            group: GROUP,
            help: "Take a mod's newest version, or the one named; counts once nobody is on the server, or with mods_apply now",
            params: &[
                Param::new(
                    "mod",
                    ParamKind::String,
                    false,
                    "The mod's id in mods.toml, or all",
                ),
                Param::new(
                    "version",
                    ParamKind::String,
                    true,
                    "The version to take; the newest without it",
                ),
            ],
            runs: Runs::Here,
        },
        Command {
            name: "mod_back",
            aliases: &[],
            group: GROUP,
            help: "Take the version a mod had before the last update",
            params: &[Param::new(
                "mod",
                ParamKind::String,
                false,
                "The mod's id in mods.toml",
            )],
            runs: Runs::Here,
        },
        Command {
            name: "mods_apply",
            aliases: &[],
            group: GROUP,
            help: "Read mods.toml again; with now, change the mods at once: every player is disconnected and has to join again",
            params: &[Param::choice(
                "when",
                &["now"],
                true,
                "now to change them at once",
            )],
            runs: Runs::Here,
        },
    ],
};

/// `mods`: each mod, and what waits.
pub(super) fn list(shared: &Hub) {
    let set = shared.mods.set();
    if set.mods.is_empty() {
        say("  no mods: romevi-server mod add <address> enters one in mods.toml");
    }
    lines(shared, &set);
    if let Some(why) = shared.mods.closed() {
        fail(&format!("nobody can join: {why}"));
    }
    if let Some(next) = shared.mods.waiting() {
        say("  waiting until nobody is on the server, or for mods_apply now:");
        lines(shared, &next);
    }
}

fn lines(shared: &Hub, set: &Set) {
    for one in &set.mods {
        let row = &one.row;
        let kind = if row.program { "program" } else { "files" };
        let from = match row.deliver {
            romevi_mods::listing::Deliver::Server => "this server",
            romevi_mods::listing::Deliver::Source => row.source.as_str(),
        };
        let newer = shared.mods.newer(&row.id);
        let newer = newer.map_or_else(String::new, |version| format!(" · {version} is out"));
        say(&format!(
            "  {:<20} {} {} by {} · {kind} · from {from} · {}{newer}",
            row.id,
            row.name,
            row.version,
            row.creator,
            row.sha256.get(..SHORT).unwrap_or_default()
        ));
    }
}

/// `mod_update <mod|all> [version]`.
pub(super) fn update(shared: &Arc<Hub>, id: &str, version: Option<&str>) {
    let every = id == ALL;
    if every && version.is_some() {
        fail("a version belongs to one mod: name it instead of all");
        return;
    }
    say("  asking where the mods come from ...");
    shared.update_mods((!every).then(|| id.to_owned()), version.map(str::to_owned));
}

/// `mod_back <mod>`.
pub(super) fn back(shared: &Arc<Hub>, id: &str) {
    shared.mod_back(id.to_owned());
}

/// `mods_apply [now]`.
pub(super) fn apply(shared: &Arc<Hub>, when: Option<&str>) {
    match when {
        None => shared.apply_mods(false),
        Some(NOW) => shared.apply_mods(true),
        Some(_) => fail("mods_apply, or mods_apply now"),
    }
}
