// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The names of a resource's files: relative, `/` between folders, each part a short name of a
//! small set of characters that means the same on every system.

/// The most parts a name has: the file and up to three folders above it.
pub(crate) const MAX_PARTS: usize = 4;
/// The longest part of a name, in bytes.
pub(crate) const MAX_PART: usize = 64;

/// Names Windows keeps for devices, with or without an extension (`con.txt` too): a file of
/// such a name cannot be made there.
const DEVICES: &[&str] = &[
    "con", "prn", "aux", "nul", "com0", "com1", "com2", "com3", "com4", "com5", "com6", "com7",
    "com8", "com9", "lpt0", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// Whether `part` may name a file or a folder. A part that starts with a dot is never valid:
/// the files being written (`.<name>.tmp`) and the system's hidden files start so.
pub(crate) fn valid_part(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or_default();
    (1..=MAX_PART).contains(&part.len())
        && part
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        && !part.starts_with('.')
        // Windows drops a dot at the end, so `a.` would be the same file as `a`.
        && !part.ends_with('.')
        && !DEVICES.iter().any(|device| stem.eq_ignore_ascii_case(device))
}

/// The parts of `name`, checked; an error says what a name may be.
pub(crate) fn parts(name: &str) -> anyhow::Result<Vec<&str>> {
    let parts: Vec<&str> = name.split('/').collect();
    if parts.len() > MAX_PARTS || !parts.iter().all(|part| valid_part(part)) {
        anyhow::bail!(
            "`{}` is not a file name: 1 to {MAX_PARTS} parts with `/` between, each 1 to \
             {MAX_PART} of A-Z a-z 0-9 . _ -, not starting or ending with a dot",
            shown(name)
        );
    }
    Ok(parts)
}

/// `name` as an error shows it: at most a line's worth.
fn shown(name: &str) -> String {
    /// How many characters of a refused name an error repeats.
    const SHOWN: usize = 80;
    name.chars().take(SHOWN).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_names_and_folders_are_names() {
        for name in [
            "a",
            "map.json",
            "maps/a.json",
            "a/b/c/d.bin",
            "x-1_y.2.txt",
            "CON1",
        ] {
            assert!(parts(name).is_ok(), "{name}");
        }
        assert_eq!(parts("maps/a.json").unwrap(), ["maps", "a.json"]);
    }

    #[test]
    fn paths_that_leave_or_mean_something_else_are_refused() {
        let long = "a".repeat(MAX_PART + 1);
        for name in [
            "",
            "/a",
            "a/",
            "a//b",
            "..",
            ".",
            "../a",
            "a/../b",
            "./a",
            "C:a",
            "C:/a",
            "a\\b",
            ".hidden",
            ".a.tmp",
            "a.",
            "con",
            "CON.txt",
            "lpt1.log",
            "nul/a",
            "a b",
            "é",
            "a/b/c/d/e",
            &long,
        ] {
            assert!(parts(name).is_err(), "{name:?}");
        }
    }

    #[test]
    fn an_error_says_what_a_name_may_be() {
        let why = parts("../secret").unwrap_err().to_string();
        assert!(
            why.contains("../secret") && why.contains("A-Z a-z 0-9"),
            "{why}"
        );
    }
}
