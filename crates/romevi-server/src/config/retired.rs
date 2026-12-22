// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Names older server.cfg files may still have: skipped with a note, or refused with a pointer
//! to the starter file. They stay because an owner's file may still hold them.
use anyhow::bail;

/// What happens to a retired name's line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// Skipped; the log says `server.cfg: <name> <note>`.
    Note(&'static str),
    /// The server does not start: the line must go.
    Refused,
}

/// A name server.cfg no longer takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Retired {
    pub name: &'static str,
    pub fate: Fate,
}

impl Retired {
    /// Skips the line with its note, or refuses it.
    pub(super) fn apply(&self) -> anyhow::Result<()> {
        match self.fate {
            Fate::Note(note) => {
                warn!("setting", "server.cfg: {} {note}", self.name);
                Ok(())
            }
            Fate::Refused => bail!(
                "{} is no longer a server.cfg setting; see server.cfg.example",
                self.name
            ),
        }
    }
}

/// A server page setting: the page is set in the portal now (Manage servers).
const PORTAL: Fate =
    Fate::Note("is ignored; set the server's page in the portal under Manage servers");
/// What the portal does now.
const REMOVED: Fate = Fate::Note(
    "was removed (the portal runs the server list and the downloads now); remove the line",
);

const fn retired(name: &'static str, fate: Fate) -> Retired {
    Retired { name, fate }
}

/// Retired first words of a line.
pub const COMMANDS: &[Retired] = &[retired("sets", PORTAL)];

/// Retired `set` names.
pub const SETTINGS: &[Retired] = &[
    retired(
        "world_population",
        Fate::Note(
            "is no longer used (the shared world's population was removed); remove the line",
        ),
    ),
    retired(
        "character_creator",
        Fate::Note(
            "was removed (the server no longer carries a character screen: a resource makes players' skins); remove the line",
        ),
    ),
    retired(
        "name_plates",
        Fate::Note(
            "was removed (the game no longer draws names over heads: a resource draws its own); remove the line",
        ),
    ),
    retired(
        "map_idle_entry",
        Fate::Note(
            "was removed (the game's \"Explore Leonida\" map entry is always removed); remove the line",
        ),
    ),
    retired(
        "body_poses",
        Fate::Note(
            "was removed (other players' bodies are always shown as their own games drew them); remove the line",
        ),
    ),
    retired(
        "body_pose_clips",
        Fate::Note(
            "was removed (the clips each body plays are always shared with its pose); remove the line",
        ),
    ),
    retired(
        "character_wheel",
        Fate::Note("was removed (the story's character wheel is always disabled); remove the line"),
    ),
    retired(
        "telemetry",
        Fate::Note(
            "was removed (players' games always record what they do on a server and send it to ROME VI; a server cannot turn it off); remove the line",
        ),
    ),
    retired(
        "anticheat_movement",
        Fate::Note("is called anticheat_category_movement now; the line is skipped"),
    ),
    retired(
        "anticheat_combat",
        Fate::Note("is called anticheat_category_combat now; the line is skipped"),
    ),
    retired(
        "anticheat_entity",
        Fate::Note("is called anticheat_category_entity now; the line is skipped"),
    ),
    retired(
        "anticheat_economy",
        Fate::Note("is called anticheat_category_economy now; the line is skipped"),
    ),
    retired(
        "anticheat_protocol",
        Fate::Note("is called anticheat_category_protocol now; the line is skipped"),
    ),
    retired(
        "anticheat_integrity",
        Fate::Note("is called anticheat_category_integrity now; the line is skipped"),
    ),
    retired(
        "anticheat_environment",
        Fate::Note("is called anticheat_category_environment now; the line is skipped"),
    ),
    retired(
        "anticheat_resource",
        Fate::Note("is called anticheat_category_resource now; the line is skipped"),
    ),
    retired("sv_description", PORTAL),
    retired("sv_tags", PORTAL),
    retired("sv_region", PORTAL),
    retired("sv_icon", PORTAL),
    retired("sv_banner", PORTAL),
    retired("master_directory", REMOVED),
    retired("launcher_files", REMOVED),
    retired("game_files", REMOVED),
    retired("directory_endpoint", REMOVED),
    retired("portal_url", Fate::Refused),
    retired("public_game_port", Fate::Refused),
    retired("resources_path", Fate::Refused),
    retired("require_launcher", Fate::Refused),
    retired("accounts_database", Fate::Refused),
    retired("script_database", Fate::Refused),
    retired("world_database", Fate::Refused),
    retired("game_mode", Fate::Refused),
    retired("story_host_profiles", Fate::Refused),
];

/// The retired first word `name`, if it is one.
pub(super) fn command(name: &str) -> Option<&'static Retired> {
    COMMANDS.iter().find(|retired| retired.name == name)
}

/// The retired `set` name `name`, if it is one.
pub(super) fn setting(name: &str) -> Option<&'static Retired> {
    SETTINGS.iter().find(|retired| retired.name == name)
}
