// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `reach`: how players reach the server now.
use super::super::paint::say;
use crate::{
    app::Hub,
    config::{Command, Runs, Table, When},
};

/// Where `help` lists these.
const GROUP: &str = "Server";

/// The commands of this group.
pub(super) const TABLE: Table = Table {
    defined_in: file!(),
    commands: &[Command {
        name: "reach",
        aliases: &[],
        group: GROUP,
        help: "How players reach the server: the home network, UPnP, and the address outside (punchable or not)",
        params: &[],
        when: When::Console,
        runs: Runs::Here,
    }],
};

/// `reach`: how players reach the server now.
pub(super) fn reach(shared: &Hub) {
    say(&format!("  reach       {}", shared.reach_line()));
}
