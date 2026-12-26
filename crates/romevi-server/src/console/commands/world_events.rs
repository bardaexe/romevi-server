// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where none of the game's street events starts: the zones, until the server restarts.
use super::super::paint::{done, fail};
use crate::{
    app::{
        Hub,
        events::{Added, OWNER},
    },
    config::{Command, EventZone, MAX_EVENT_ZONES, Param, Runs, Table, When},
};
use romevi_script::ParamKind;

/// Where `help` lists these.
const GROUP: &str = "Settings";

/// The commands of this group.
pub(super) const TABLE: Table = Table {
    defined_in: file!(),
    commands: &[
        Command {
            name: "add_world_event_free_zone",
            aliases: &[],
            group: GROUP,
            help: "Keep a part of the map free of the game's street events (until restart)",
            params: &[
                Param::new("name", ParamKind::String, false, "Your name for the zone"),
                Param::new("x", ParamKind::Number, false, "Its middle"),
                Param::new("y", ParamKind::Number, false, "Its middle"),
                Param::new("z", ParamKind::Number, false, "Its middle"),
                Param::new("radius", ParamKind::Number, false, "Metres, 1 to 10000"),
            ],
            when: When::Live,
            runs: Runs::Here,
        },
        Command {
            name: "remove_world_event_free_zone",
            aliases: &[],
            group: GROUP,
            help: "Take back a zone added before",
            params: &[Param::new(
                "name",
                ParamKind::String,
                false,
                "As it was added",
            )],
            when: When::Live,
            runs: Runs::Here,
        },
    ],
};

/// `add_world_event_free_zone`: the zone, in the place of an earlier one of its name.
pub(super) fn add_zone(shared: &Hub, args: &[&str]) {
    let zone = match EventZone::parse(args) {
        Ok(zone) => zone,
        Err(why) => return fail(&why),
    };
    let name = zone.name.clone();
    match shared.add_event_zone(OWNER, zone) {
        Added::New => done(&format!(
            "zone {name} added (until the server restarts; [world_events.free_zones.{name}] in server.toml keeps it)"
        )),
        Added::Moved => done(&format!("zone {name} replaced")),
        Added::Full => fail(&format!(
            "there are {MAX_EVENT_ZONES} world event free zones already"
        )),
    }
}

/// `remove_world_event_free_zone`.
pub(super) fn remove_zone(shared: &Hub, name: &str) {
    if shared.remove_event_zone(OWNER, name) {
        done(&format!("zone {name} removed"));
    } else {
        fail(&format!("there is no world event free zone {name}"));
    }
}
