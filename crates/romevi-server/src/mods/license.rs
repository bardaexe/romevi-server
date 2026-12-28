// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether a mod's licence lets the server hand its file on.

/// Licences that allow passing a file on unchanged, by how their names begin.
const FREE: [&str; 17] = [
    "mit",
    "bsd",
    "0bsd",
    "isc",
    "apache-",
    "mpl-",
    "gpl",
    "lgpl",
    "agpl",
    "cc0",
    "cc-by-4",
    "cc-by-3",
    "cc-by-sa",
    "unlicense",
    "zlib",
    "ofl-",
    "wtfpl",
];
/// Parts of a licence's name that take that back for a server.
const LIMITED: [&str; 2] = ["-nc", "-nd"];

/// Whether `license` allows it; none stated means that its creator keeps all rights.
pub(crate) fn passes_on(license: &str) -> bool {
    let name = license.trim().to_lowercase().replace(' ', "-");
    FREE.iter().any(|free| name.starts_with(free))
        && !LIMITED.iter().any(|part| name.contains(part))
}

#[cfg(test)]
mod tests {
    use super::passes_on;

    #[test]
    fn only_a_licence_that_says_so_lets_a_file_be_handed_on() {
        for free in [
            "MIT",
            "GPL-3.0-only",
            "gpl-3.0",
            "Apache-2.0",
            "CC-BY-4.0",
            "CC BY-SA 4.0",
        ] {
            assert!(passes_on(free), "{free}");
        }
        for kept in [
            "",
            "CC-BY-NC-4.0",
            "CC-BY-NC-SA-4.0",
            "CC-BY-ND-4.0",
            "proprietary",
            "other",
        ] {
            assert!(!passes_on(kept), "{kept}");
        }
    }
}
