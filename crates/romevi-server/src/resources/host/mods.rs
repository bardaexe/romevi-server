// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's mods beside the running resources: their files stream as a resource's do, under
//! `mod-<id>`, and a player whose game cannot take them does not stay.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Instant;

use romevi_mods::listing::{Deliver, resource_of};
use romevi_session::assets::AssetFile;
use romevi_session::assets::kind::{Kind, extension_of};
use romevi_session::assets::name::STREAM_FOLDER;
use romevi_session::assets::state::Failure;

use super::Host;
use crate::mods::Set;
use crate::mods::set::Mod;
use crate::mods::store::GameFile;
use crate::resources::assets::scan::ScannedFile;
use crate::resources::assets::{Extra, Served};

/// Why a game has to be started for a server with programs among its mods.
pub(super) const NEEDS_START: &str = "server-mods";
/// What a player reads whose game never had the mods' files.
const TOO_SLOW: &str =
    "This server needs its mods, and your game did not get them ready in time. Join again.";

/// A mod's file as the asset index lists one. Its owner chose the mod, so it may stand in for a
/// file of the game's.
fn scanned(file: &GameFile) -> ScannedFile {
    ScannedFile {
        file: AssetFile {
            path: format!("{STREAM_FOLDER}/{}", file.leaf),
            kind: extension_of(&file.leaf).map_or(Kind::Data, |known| known.kind),
            size: file.size,
            hash: file.blake3.clone(),
            replace: true,
            game_name: None,
        },
        disk: file.disk.clone(),
        modified: file.modified,
    }
}

/// The files of every mod that has some, under its name in the index.
pub(super) fn streamed(set: &Set) -> Vec<(String, Vec<ScannedFile>)> {
    let mods = set.mods.iter().filter(|one| !one.files.is_empty());
    mods.map(|one| {
        let files = one.files.iter().map(scanned).collect();
        (resource_of(&one.row.id), files)
    })
    .collect()
}

/// The hashes of the game's files of `mods`.
fn hashes<'a>(mods: impl Iterator<Item = &'a Mod>) -> BTreeSet<String> {
    mods.flat_map(|one| &one.files)
        .map(|file| file.blake3.clone())
        .collect()
}

/// What the mods change about the files handed out: those players fetch at the source are not,
/// and programs' packages are, if the server hands them on.
pub(super) fn extra(set: &Set) -> Extra {
    let here = |one: &&Mod| {
        one.row.deliver == Deliver::Server
            || one.row.second.as_deref() == Some(crate::mods::settings::SERVER)
    };
    let served = hashes(set.mods.iter().filter(here));
    let mut withheld = hashes(set.mods.iter().filter(|one| !here(one)));
    withheld.retain(|hash| !served.contains(hash));
    let packages = set.mods.iter().filter_map(|one| {
        let disk = one.package.clone()?;
        let modified = std::fs::metadata(&disk).ok()?.modified().ok()?;
        let served = Served {
            disk,
            size: one.row.size,
            modified,
        };
        Some((one.row.blake3.clone(), served))
    });
    Extra {
        withheld,
        packages: packages.collect(),
    }
}

impl Host {
    /// The mods players join with now.
    pub(super) fn server_mods(&self) -> Arc<Set> {
        let shared = self.world.as_ref().and_then(std::sync::Weak::upgrade);
        shared.map(|shared| shared.mods.set()).unwrap_or_default()
    }

    /// Whether players need files of the server's mods.
    fn mods_have_files(&self) -> bool {
        let set = self.server_mods();
        set.mods.iter().any(|one| !one.files.is_empty())
    }

    /// Lets go of the players whose games do not get any further with the mods' files: they would
    /// stay without what everyone else has. A development server's bots say nothing and stay.
    pub fn mods_maintain(&mut self, now: Instant) {
        if !self.mods_have_files() {
            return;
        }
        let Some(shared) = self.world.as_ref().and_then(std::sync::Weak::upgrade) else {
            return;
        };
        let here = self.connections.iter().filter(|(_, held)| **held != 0);
        let players: Vec<u64> = here.map(|(player, _)| *player).collect();
        let stuck = match shared.asset_states.lock() {
            Ok(mut states) => states.stuck(&players, shared.requires_launcher(), now),
            Err(_) => return,
        };
        for player in stuck {
            self.drop_player(player, TOO_SLOW);
        }
    }

    /// `source`'s game cannot take the streamed files. With files of a server mod among them the
    /// player would play without what everyone else has: they leave, and read why.
    pub(super) fn mods_failed(&mut self, source: u64, failure: Failure) {
        if !self.mods_have_files() {
            return;
        }
        let why = match failure {
            Failure::Declined => "you did not allow the download",
            Failure::Limit => "they are larger than your settings allow",
            Failure::Hash => "a file did not arrive as the server sent it",
            Failure::Disk => "your disk is full or cannot be written",
            Failure::Build => "your game version is not supported",
        };
        self.drop_player(
            source,
            &format!("This server needs its mods, and your game does not have them: {why}."),
        );
    }
}
