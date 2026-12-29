// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A path as people write it.

use std::path::Path;

/// `path` for a message: without the `\\?\` Windows puts before a drive's letter in a path it
/// looked up.
pub fn shown(path: &Path) -> String {
    let text = path.display().to_string();
    match text.strip_prefix(r"\\?\") {
        Some(plain) if plain.as_bytes().get(1) == Some(&b':') => plain.to_owned(),
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_shown_as_it_is_written() {
        for (path, said) in [
            (r"\\?\C:\server\db", r"C:\server\db"),
            (r"\\?\UNC\nas\server", r"\\?\UNC\nas\server"),
            ("/srv/db", "/srv/db"),
            ("db", "db"),
        ] {
            assert_eq!(shown(Path::new(path)), said);
        }
    }
}
