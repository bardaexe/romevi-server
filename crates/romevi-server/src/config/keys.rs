// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The keys of server.toml that are not settings: lists, tables of the owner's own names, and
//! the few values the console changes with a command of its own. Declared once, here; the
//! reader, the reference and the JSON schema all read this list.
use super::{
    registry::{Place, Value, When, place},
    values::{DEFAULT_HOSTNAME, MAX_HOSTNAME, MAX_PLAYER_NAME},
};

/// What a key of the reader's own holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// `include`: other files of the server's folder.
    Files,
    /// `server.name`: text of at least one character on one line.
    Name,
    /// `server.max_players`: how many players fit.
    Slots,
    /// `network.listen`: an address and a port.
    Address,
    /// `players.blocked_names`: words without white space.
    BlockedNames,
    /// `resources.start`: resources and `[category]` folders, in order.
    Resources,
    /// `visibility.occluders`: a table for each box.
    Occluders,
    /// `world_events.free_zones`: a table for each zone.
    EventZones,
    /// `permissions`: a table for each principal.
    Permissions,
    /// `variables`: any key, for resources.
    Variables,
}

/// A key of server.toml the reader keeps itself.
#[derive(Clone, Copy, Debug)]
pub struct FileKey {
    pub place: Place,
    pub shape: Shape,
    /// The console command that changes it on a running server, if one does.
    pub console: Option<&'static str>,
    pub default: Value,
    pub when: When,
}

impl FileKey {
    /// The name `set` and `Server.GetSetting` know it by, if they do.
    pub fn setting_name(&self) -> Option<&'static str> {
        self.console
            .filter(|_| matches!(self.shape, Shape::Name | Shape::Slots))
    }

    /// Whether secrets.toml may hold it: a variable may be a password.
    pub fn may_be_secret(&self) -> bool {
        self.shape == Shape::Variables
    }

    /// Whether it is a table whose keys the owner names.
    pub fn is_table(&self) -> bool {
        matches!(
            self.shape,
            Shape::Occluders | Shape::EventZones | Shape::Permissions | Shape::Variables
        )
    }
}

/// The most words `players.blocked_names` holds, all files together.
pub const MAX_BLOCKED_NAMES: usize = 4096;
/// The longest word of `players.blocked_names`, in characters.
pub const MAX_BLOCKED_NAME: usize = MAX_PLAYER_NAME;
/// The longest `server.name`, in characters.
pub const MAX_NAME: usize = MAX_HOSTNAME;
/// The keys of a principal's table under `permissions`: what it joins and who joins it, then
/// what it may and may not do.
pub const PRINCIPAL_KEYS: [&str; 4] = [MEMBERS, INHERITS, ALLOW, DENY];
pub(super) const MEMBERS: &str = "members";
pub(super) const INHERITS: &str = "inherits";
pub(super) const ALLOW: &str = "allow";
pub(super) const DENY: &str = "deny";
/// The keys of a box's table under `visibility.occluders`.
pub const OCCLUDER_KEYS: [&str; 3] = [CENTER, SIZE, HEADING];
pub(super) const CENTER: &str = "center";
pub(super) const SIZE: &str = "size";
pub(super) const HEADING: &str = "heading";
/// The keys of a zone's table under `world_events.free_zones`.
pub const EVENT_ZONE_KEYS: [&str; 2] = [CENTER, RADIUS];
pub(super) const RADIUS: &str = "radius";

/// Every key of the reader's own, in the starter's order.
pub const KEYS: &[FileKey] = &[
    FileKey {
        place: place("", "include"),
        shape: Shape::Files,
        console: Some("exec"),
        default: Value::List(&[]),
        when: When::Start,
    },
    FileKey {
        place: place("server", "name"),
        shape: Shape::Name,
        console: Some("sv_hostname"),
        default: Value::Text(DEFAULT_HOSTNAME),
        when: When::Live,
    },
    FileKey {
        place: place("server", "max_players"),
        shape: Shape::Slots,
        console: Some("sv_maxclients"),
        default: Value::Whole(romevi_session::MAX_PLAYERS as u64),
        when: When::Live,
    },
    FileKey {
        place: place("network", "listen"),
        shape: Shape::Address,
        console: None,
        default: Value::Text(romevi_session::DEFAULT_ADDRESS),
        when: When::Start,
    },
    FileKey {
        place: place("players", "blocked_names"),
        shape: Shape::BlockedNames,
        console: None,
        default: Value::List(&[]),
        when: When::Start,
    },
    FileKey {
        place: place("resources", "start"),
        shape: Shape::Resources,
        console: Some("ensure"),
        default: Value::List(&[]),
        when: When::Live,
    },
    FileKey {
        place: place("visibility", "occluders"),
        shape: Shape::Occluders,
        console: Some("occluder"),
        default: Value::Unset,
        when: When::Live,
    },
    FileKey {
        place: place("world_events", "free_zones"),
        shape: Shape::EventZones,
        console: Some("add_world_event_free_zone"),
        default: Value::Unset,
        when: When::Live,
    },
    FileKey {
        place: place("", "permissions"),
        shape: Shape::Permissions,
        console: Some("add_ace"),
        default: Value::Unset,
        when: When::Live,
    },
    FileKey {
        place: place("", "variables"),
        shape: Shape::Variables,
        console: Some("set"),
        default: Value::Unset,
        when: When::Live,
    },
];
