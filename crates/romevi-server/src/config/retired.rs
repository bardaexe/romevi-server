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

const ALWAYS_UPDATED: &str = "the server always installs newer builds now, so this line counts for nothing and can be deleted";

const RETIRED: &[Retired] = &[
    Retired {
        table: Some("updates"),
        name: "automatic",
        says: ALWAYS_UPDATED,
    },
    Retired {
        table: None,
        name: "sv_autoupdate",
        says: ALWAYS_UPDATED,
    },
    Retired {
        table: None,
        name: "directory_endpoint",
        says: "it was removed and counts for nothing; the address of the list this server reports to is server_list under [network] now",
    },
];

/// What the log says of `name`, written in the table at `path`, when it is a key that is gone.
pub(super) fn retired(path: &str, name: &str) -> Option<&'static str> {
    RETIRED
        .iter()
        .find(|gone| gone.name == name && gone.table.is_none_or(|table| table == path))
        .map(|gone| gone.says)
}
