// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the code says, read from the running code: the globals scripts get, the classes, the
//! console's commands, the lines server.cfg reads, the settings' ranges and defaults, the
//! manifest's keys and the events, all as the server's and the runtime's typed tables give them
//! (`romevi_server::reference`, `romevi_script::reference`). No source file is read.
use romevi_script::reference::{self as script_reference, ClassRecord, Global};
use romevi_server::reference::{self as server_reference, ConsoleCommand, Takes};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub struct Facts {
    /// The classes the runtime's class helper recorded, by side (`server`, `ingame`).
    pub records: BTreeMap<&'static str, Vec<ClassRecord>>,
    pub server: Vec<Global>,
    pub ingame: Vec<Global>,
    pub base_server: Vec<Global>,
    pub base_game: Vec<Global>,
    pub commands: Vec<ConsoleCommand>,
    pub player_commands: Vec<&'static str>,
    pub restart: Vec<&'static str>,
    pub start_only: Vec<&'static str>,
    pub world: Vec<(&'static str, Takes)>,
    pub levels: Vec<(&'static str, &'static str)>,
    pub topics: Vec<(&'static str, &'static str)>,
    /// The keys a manifest may have.
    pub manifest_keys: Vec<&'static str>,
    pub default_aces: Vec<(String, String, bool)>,
    /// Event names the server and the runtime raise or hear.
    pub events: BTreeSet<String>,
    /// The first words server.cfg reads (`sv_maxclients`, `set`...).
    pub directives: BTreeSet<String>,
    /// The names `set` treats as the server's own (besides the shared world's).
    pub settings: BTreeSet<String>,
    /// The natives table's header: the game build.
    pub game_build: String,
}

impl Facts {
    pub fn read(root: &Path) -> anyhow::Result<Self> {
        let lua = |result: romevi_script::mlua::Result<Vec<Global>>| {
            result.map_err(|e| anyhow::anyhow!("{e}"))
        };
        let natives = std::fs::read_to_string(root.join("crates/romevi-session/data/natives.tsv"))?;
        let game_build = natives
            .lines()
            .find_map(|line| line.strip_prefix("# Game build "))
            .and_then(|rest| rest.split_whitespace().next())
            .unwrap_or_default()
            .to_owned();
        let (server, classes) = server_reference::script_surface()?;
        Ok(Self {
            records: BTreeMap::from([
                ("server", classes),
                (
                    "ingame",
                    script_reference::in_game_records().map_err(|e| anyhow::anyhow!("{e}"))?,
                ),
            ]),
            server,
            ingame: lua(script_reference::in_game())?,
            base_server: lua(script_reference::baseline_server())?,
            base_game: lua(script_reference::baseline_game())?,
            commands: server_reference::console_commands(),
            player_commands: server_reference::player_commands(),
            restart: server_reference::restart_settings(),
            start_only: server_reference::start_only(),
            world: server_reference::world_settings(),
            levels: server_reference::log_levels(),
            topics: server_reference::log_topics(),
            manifest_keys: script_reference::MANIFEST_KEYS.to_vec(),
            default_aces: server_reference::default_aces(),
            events: server_reference::events()
                .into_iter()
                .chain(script_reference::EVENTS.iter().copied())
                .map(str::to_owned)
                .collect(),
            directives: names(server_reference::directives()),
            settings: names(server_reference::server_settings()),
            game_build,
        })
    }

    /// The globals of `side` (`server`, `ingame`), and Lua's own that it keeps.
    pub fn side(&self, side: &str) -> (&[Global], &[Global]) {
        match side {
            "server" => (&self.server, &self.base_server),
            _ => (&self.ingame, &self.base_game),
        }
    }
}

/// The names of a list, as a set.
fn names(list: Vec<&'static str>) -> BTreeSet<String> {
    list.into_iter().map(str::to_owned).collect()
}
