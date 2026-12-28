// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Keys a published server took and this one no longer has. A server updates itself, so a file
//! written for the build before must not stop the start: such a key counts for nothing, and the
//! log says so in one line.

/// A key that is gone.
struct Retired {
    /// The table it was under; none when it counts wherever it is written, which is so for the
    /// console's names.
    table: Option<&'static str>,
    name: &'static str,
    /// What the log says of it.
    says: &'static str,
}

const RETIRED: &[Retired] = &[
    Retired {
        table: None,
        name: "stamina",
        says: "it is no longer a setting: stamina is as in the game, and a resource changes it with SetGameSystem; this line counts for nothing and can be deleted",
    },
    Retired {
        table: None,
        name: "story_door_locks",
        says: "it is no longer a setting: the doors the story keeps locked are always open, except those a resource locks; this line counts for nothing and can be deleted",
    },
];

/// What the log says of `name`, written in the table at `path`, when it is a key that is gone.
pub(super) fn retired(path: &str, name: &str) -> Option<&'static str> {
    RETIRED
        .iter()
        .find(|gone| gone.name == name && gone.table.is_none_or(|table| table == path))
        .map(|gone| gone.says)
}

/// What the console says of `name`, set there, when it was the console's name of a setting that is
/// gone.
pub(crate) fn retired_setting(name: &str) -> Option<&'static str> {
    RETIRED
        .iter()
        .find(|gone| gone.name == name && gone.table.is_none())
        .map(|gone| gone.says)
}
