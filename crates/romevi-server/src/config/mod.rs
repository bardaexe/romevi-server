// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Reading server.cfg: the server's whole configuration, one directive a line.
//!
//! Only the commands and settings of the [`Registry`] it is given are understood (and the
//! retired names, which are skipped with a note or refused); anything else stops the start
//! with the file and line at fault. Lines are data: nothing here runs a shell, a program or Lua.
//! `exec` pulls in another file of the same folder (permissions.cfg, for one), within limits on
//! nesting and size.
use anyhow::Context;
use std::{
    fs,
    io::{ErrorKind, Write},
    net::SocketAddr,
    path::{Path, PathBuf},
};
pub mod keys;
pub mod occluder;
mod reader;
pub mod registry;
pub mod retired;
mod text;
mod tokenize;
mod values;
pub use keys::{FileKey, KEYS, Shape};
pub(crate) use reader::{MAX_DEPTH, MAX_FILE};
pub(crate) use registry::choice;
pub use registry::{
    Command, MAX_SECONDS, Param, Place, Registry, Runs, Setting, Table, Takes, Value, When, place,
};
pub(crate) use text::decode as decode_text;
pub(crate) use tokenize::words;
pub use values::DEFAULT_HOSTNAME;
pub(crate) use values::{
    LICENSE_PREFIX, MAX_HOSTNAME, MAX_PLAYER_NAME, MAX_VARIABLE_NAME, MAX_VARIABLE_VALUE,
    MAX_VARIABLES, MIN_SLOTS, VOICE_RADIUS, is_category, switch, valid_hostname,
    valid_variable_name,
};

/// The starter files `romevi-server init` writes, built into the program.
const STARTERS: [(&str, &str); 2] = [
    ("server.cfg", include_str!("../../../../server.cfg.example")),
    (
        "permissions.cfg",
        include_str!("../../../../permissions.cfg.example"),
    ),
];
/// What server.cfg (and the files it runs) set up. Plain data: the program applies it.
#[derive(Debug, Default)]
pub struct Settings {
    /// `sv_hostname`: the server's name for its owner (the list's page is set on the portal).
    pub hostname: Option<String>,
    /// `endpoint_add_tcp`: the listen line's old name, used when there is no UDP line.
    pub tcp: Option<SocketAddr>,
    /// `endpoint_add_udp`: the address the server listens on.
    pub udp: Option<SocketAddr>,
    /// `sv_maxclients`: the player slots asked for.
    pub capacity: Option<usize>,
    /// The folder server.cfg is in (canonical); the console's `exec` reads files there.
    pub config_directory: PathBuf,
    /// `resources` in that folder.
    pub resources: PathBuf,
    /// `ensure`/`start`: resources and `[category]` names to start, in order, each once.
    pub starts: Vec<String>,
    /// `db/profiles.redb`: profiles, sign-in keys, bans and the server key.
    pub accounts: PathBuf,
    /// `db/framework.sqlite`: what resources save.
    pub script_database: PathBuf,
    /// `db/world.sqlite`: the shared world and its money.
    pub world_database: PathBuf,
    /// `set world_weather`: the weather hash at start.
    pub world_weather: Option<u32>,
    /// `set voice_radius`: how far voices carry, in metres; none turns voice off.
    pub voice_radius: Option<f32>,
    /// `add_blocked_name`: words player names may not contain, besides the default list.
    pub blocked_names: Vec<String>,
    /// `set license_key`: the portal's key for this server. Never logged.
    pub license_key: Option<String>,
    /// `set sv_relay_secret`: the secret shared with the owner's relays. Never logged, never a
    /// variable.
    pub relay_secret: Option<romevi_relay::Secret>,
    /// `set development_mode on`: a development server on this PC, without a license, that
    /// lets in players without an account (the `bot` command's headless players).
    pub development: bool,
    /// `add_ace`, `remove_ace`, `add_principal`, `remove_principal`, in file order.
    pub permissions: romevi_script::ace::Permissions,
    /// Every other `set`: variables for resources and the shared world's settings.
    pub convars: Vec<(String, String)>,
    /// `occluder`: boxes that block sight, by name, in file order (`occluder_remove` takes one
    /// out again).
    pub occluders: Vec<occluder::OccluderLine>,
}

impl Settings {
    /// First run: writes server.cfg and permissions.cfg into `directory` (made if missing),
    /// each only if no file of that name is there. Returns the files written.
    pub fn initialize(directory: &Path) -> anyhow::Result<Vec<PathBuf>> {
        fs::create_dir_all(directory).with_context(|| format!("making {}", directory.display()))?;
        let mut written = Vec::new();
        for (name, text) in STARTERS {
            let path = directory.join(name);
            // create_new checks and creates in one step: an owner's file is never replaced.
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(mut file) => {
                    file.write_all(text.as_bytes())
                        .with_context(|| format!("writing {}", path.display()))?;
                    written.push(path);
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                Err(error) => {
                    return Err(error).with_context(|| format!("writing {}", path.display()));
                }
            }
        }
        Ok(written)
    }

    /// Reads server.cfg at `path` and every file it runs, knowing the commands and settings of
    /// `registry`. Opens and creates nothing, but `set verbosity` changes the log's level at
    /// once.
    pub fn load(path: &Path, registry: &Registry) -> anyhow::Result<Self> {
        let path = path.canonicalize().context("server.cfg")?;
        let root = path.parent().context("server.cfg directory")?.to_path_buf();
        let mut settings = Settings::default();
        settings.file(registry, &root, &path, &mut Vec::new())?;
        let db = root.join("db");
        settings.resources = root.join("resources");
        settings.accounts = db.join("profiles.redb");
        settings.script_database = db.join("framework.sqlite");
        settings.world_database = db.join("world.sqlite");
        settings.config_directory = root;
        Ok(settings)
    }

    /// The UDP address the server listens on, and a warning for the owner if the file says it
    /// the old way: `endpoint_add_udp`; else `endpoint_add_tcp`'s address (older files), with a
    /// warning to rename the line; else [`romevi_session::DEFAULT_ADDRESS`]. When both lines
    /// are there, UDP's wins, and a different TCP address is said to be ignored.
    pub fn listen(&self) -> (SocketAddr, Option<String>) {
        match (self.udp, self.tcp) {
            (Some(udp), Some(tcp)) if tcp != udp => (
                udp,
                Some(format!(
                    "server.cfg: endpoint_add_tcp \"{tcp}\" is ignored; the server listens on UDP {udp} (endpoint_add_udp) only"
                )),
            ),
            (Some(udp), _) => (udp, None),
            (None, Some(tcp)) => (
                tcp,
                Some(format!(
                    "server.cfg: endpoint_add_tcp is now endpoint_add_udp: listening on UDP {tcp}; rename the line, and make sure UDP port {} is open",
                    tcp.port()
                )),
            ),
            (None, None) => (
                romevi_session::DEFAULT_ADDRESS
                    .parse()
                    .expect("the default address parses"),
                None,
            ),
        }
    }
}

#[cfg(test)]
mod tests;
