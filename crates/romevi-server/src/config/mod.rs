// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Reading server.toml: the server's whole configuration, in TOML.
//!
//! server.toml may include other files of its folder (permissions.toml, for one), and the
//! secrets are in secrets.toml beside it (`files`). Every table and key is looked up in the
//! [`Registry`] (`walk`): one it does not have, or a value of the wrong kind, is a problem with
//! its file, line and column. All problems of all files are found before the start stops, so an
//! owner fixes them in one go. The files are data: nothing here runs a shell, a program or Lua.
use anyhow::Context;
use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
};
mod document;
mod event_zone;
mod files;
pub mod keys;
pub mod occluder;
mod own;
mod password;
mod permissions;
pub(crate) mod private;
mod problems;
pub mod registry;
mod retired;
mod starters;
mod statement;
mod text;
pub mod typed;
mod values;
mod walk;
pub(crate) use document::Document;
pub(crate) use event_zone::MAX_EVENT_ZONES;
pub use event_zone::{
    EventZone, MAX_RADIUS as MAX_EVENT_ZONE_RADIUS, MIN_RADIUS as MIN_EVENT_ZONE_RADIUS,
};
pub(crate) use files::{Reading, find, read};
pub use files::{SECRETS_FILE, shown};
pub use keys::{FileKey, KEYS, Shape};
pub use password::Password;
pub(crate) use permissions::to_keep;
pub use problems::Problems;
pub use registry::{
    Command, MAX_SECONDS, Param, Place, Registry, Runs, Setting, Table, Takes, Value, When, place,
};
pub(crate) use retired::retired_setting;
pub(crate) use statement::{Says, last_of_each};
pub use values::DEFAULT_HOSTNAME;
pub(crate) use values::{
    LICENSE_PREFIX, MAX_HOSTNAME, MAX_PLAYER_NAME, MAX_VARIABLE_NAME, MAX_VARIABLE_VALUE,
    MAX_VARIABLES, MIN_SLOTS, VOICE_RADIUS, is_category, switch, valid_hostname,
    valid_variable_name, valid_variable_value,
};
pub(crate) use {problems::closest, registry::choice, starters::SPAWN_RESOURCE};

/// The file a server reads its configuration from.
pub const CONFIG_FILE: &str = "server.toml";
/// The file the starter includes for who may do what.
pub const PERMISSIONS_FILE: &str = "permissions.toml";
/// The file that names the server's mods, read by `crate::mods` alone.
pub(crate) const MODS_FILE: &str = "mods.toml";

/// What the configuration sets up. Plain data: the program applies it.
#[derive(Debug, Default)]
pub struct Settings {
    /// `server.name`: the server's name for its owner (the list's page is set on the portal).
    pub hostname: Option<String>,
    /// `network.listen`: the address the server listens on (UDP).
    pub address: Option<SocketAddr>,
    /// `server.max_players`: the player slots asked for.
    pub capacity: Option<usize>,
    /// The folder server.toml is in (canonical); the console's `exec` reads files there.
    pub config_directory: PathBuf,
    /// `resources` in that folder.
    pub resources: PathBuf,
    /// `resources.start`: resources and `[category]` names to start, in order, each once.
    pub starts: Vec<String>,
    /// `db/profiles.redb`: profiles, sign-in keys, bans and the server key.
    pub accounts: PathBuf,
    /// `db/framework.sqlite`: what resources save.
    pub script_database: PathBuf,
    /// `db/world.sqlite`: the shared world and its money.
    pub world_database: PathBuf,
    /// `world.weather`: the weather hash at start.
    pub world_weather: Option<u32>,
    /// `voice.radius`: how far voices carry, in metres; none turns voice off.
    pub voice_radius: Option<f32>,
    /// `players.blocked_names`: words player names may not contain, besides the default list.
    pub blocked_names: Vec<String>,
    /// `server.license_key`: the portal's key for this server. Never logged.
    pub license_key: Option<String>,
    /// `network.relay_secret`: the secret shared with the owner's relays. Never logged, never a
    /// variable.
    pub relay_secret: Option<romevi_relay::Secret>,
    /// `rcon.password`: the password of the console from elsewhere. Never logged, never a variable.
    pub rcon_password: Option<romevi_session::console::Typed>,
    /// `database.password`: the resources' database's. Never logged, never a variable.
    pub database_password: Option<Password>,
    /// `server.development`: a development server on this PC, without a license, that
    /// lets in players without an account (the `bot` command's headless players).
    pub development: bool,
    /// `permissions`: who may do what.
    pub permissions: romevi_script::ace::Permissions,
    /// The variables for resources and every other setting, by the console's name.
    pub convars: Vec<(String, String)>,
    /// The variables secrets.toml gives: the console never shows their values.
    pub secret_variables: Vec<String>,
    /// `server.verbosity`: how much the log shows.
    pub verbosity: Option<crate::log::Level>,
    /// Each file read, by its path in the server's folder.
    pub files: Vec<String>,
    /// `visibility.occluders`: boxes that block sight, by name, in file order.
    pub occluders: Vec<occluder::OccluderLine>,
    /// `world_events.free_zones`: where none of the game's street events starts, by name.
    pub event_zones: Vec<EventZone>,
}

impl Settings {
    /// Reads the configuration that begins at `path`, knowing the settings and keys of
    /// `registry`; the error is every problem found ([`Problems`]). Opens and changes nothing
    /// else.
    pub fn load(path: &Path, registry: &Registry) -> anyhow::Result<Self> {
        let (root, reading) = Self::reading(path, registry, &[])?;
        for line in statement::replaced(&reading.statements) {
            info!("setting", "{line}");
        }
        for note in &reading.notes {
            warn!("setting", "{note}");
        }
        Ok(Self::in_folder(root).take_all(reading)?)
    }

    /// [`Self::load`] without a word in the log: for a look at what the files say now.
    pub fn look(path: &Path, registry: &Registry) -> anyhow::Result<Self> {
        Self::look_with(path, registry, &[])
    }

    /// [`Self::look`] as if the files named in `instead` had those texts (by their names in the
    /// server's folder): whether a change would be taken, before it is written.
    pub(crate) fn look_with(
        path: &Path,
        registry: &Registry,
        instead: &[(String, String)],
    ) -> anyhow::Result<Self> {
        let (root, reading) = Self::reading(path, registry, instead)?;
        Ok(Self::in_folder(root).take_all(reading)?)
    }

    /// The files of the server's folder that the configuration beginning at `path` reads now, those
    /// it includes among them, by name.
    pub(crate) fn files_read(path: &Path, registry: &Registry) -> anyhow::Result<Vec<String>> {
        Ok(Self::reading(path, registry, &[])?.1.files)
    }

    /// The server's folder and what the configuration that begins at `path` says.
    fn reading(
        path: &Path,
        registry: &Registry,
        instead: &[(String, String)],
    ) -> anyhow::Result<(PathBuf, Reading)> {
        let path = path
            .canonicalize()
            .with_context(|| format!("reading {}", path.display()))?;
        let root = path.parent().context("the server's folder")?.to_path_buf();
        let reading = files::read_with(registry, &root, &path, instead);
        Ok((root, reading))
    }

    /// Nothing set, in the server's folder `root`.
    fn in_folder(root: PathBuf) -> Self {
        let db = root.join("db");
        Self {
            resources: root.join("resources"),
            accounts: db.join("profiles.redb"),
            script_database: db.join("framework.sqlite"),
            world_database: db.join("world.sqlite"),
            config_directory: root,
            ..Self::default()
        }
    }

    /// What a file called `name` with `text` would add to a configuration, or its problems. The
    /// files it includes are not looked for: the reference checks its examples so.
    pub fn check_text(name: &str, text: &str, registry: &Registry) -> Result<Self, Problems> {
        Self::default().take_all(files::read_text(registry, name, text))
    }

    /// These settings with every statement of `reading` taken, or everything wrong with it.
    fn take_all(mut self, reading: Reading) -> Result<Self, Problems> {
        let mut problems = reading.problems;
        self.files = reading.files;
        for statement in reading.statements {
            let spot = statement.spot.clone();
            if let Err(why) = self.take(statement) {
                problems.add(&spot, format!("{why:#}"));
            }
        }
        if problems.is_empty() {
            Ok(self)
        } else {
            Err(problems)
        }
    }

    /// The UDP address the server listens on: `network.listen`, else
    /// [`romevi_session::DEFAULT_ADDRESS`].
    pub fn listen(&self) -> SocketAddr {
        self.address.unwrap_or_else(|| {
            romevi_session::DEFAULT_ADDRESS
                .parse()
                .expect("the default address parses")
        })
    }
}

#[cfg(test)]
mod tests;
