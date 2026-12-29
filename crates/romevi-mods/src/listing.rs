// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The list of a server's mods as it tells launchers, a page at a time, with a mark that changes
//! whenever the list does.

use serde::{Deserialize, Serialize};

use crate::sha256;

/// The longest id, in bytes: with [`RESOURCE_PREFIX`] it is a resource's name.
pub const MAX_ID: usize = 48;
/// What the name of a mod's files in the asset index begins with.
pub const RESOURCE_PREFIX: &str = "mod-";
/// The longest name, creator, version and licence, in characters.
pub const MAX_NAME: usize = 64;
pub const MAX_VERSION: usize = 32;
/// The most mods a server has, and the most programs among them.
pub const MAX_MODS: usize = 64;
pub const MAX_PROGRAMS: usize = 8;
/// The bytes of mods one answer to a launcher holds.
const PAGE_BYTES: usize = 5 * 1024;

/// Who hands the package to players.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Deliver {
    /// The server itself.
    Server,
    /// The address it came from.
    Source,
}

/// A file at Vice Mods, by their ids.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViceMods {
    pub version: String,
    pub file: String,
}

/// One mod as a launcher is told of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub id: String,
    pub name: String,
    pub version: String,
    pub creator: String,
    pub license: String,
    /// `github`, `gitlab`, `codeberg`, `vipermods`, `vicemods` or `own`.
    pub source: String,
    /// An `https` address to show, or nothing.
    pub page: String,
    pub program: bool,
    pub sha256: String,
    pub blake3: String,
    pub size: u64,
    pub deliver: Deliver,
    /// Where it is fetched with [`Deliver::Source`]; empty for Vice Mods.
    pub url: String,
    pub vicemods: Option<ViceMods>,
    /// Another `https` address, or `server`, for when the first one fails.
    pub second: Option<String>,
    /// The files the framework loads of a program.
    pub entry: Vec<String>,
}

/// `text` without line breaks and characters that hide or turn others, at most `most` characters.
pub fn clean(text: &str, most: usize) -> String {
    let turns = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    let plain: String = text
        .chars()
        .map(|c| if turns(c) { ' ' } else { c })
        .collect();
    let words = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    words
        .chars()
        .take(most)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

/// Whether `id` may name a mod: small letters, digits, `_` and `-`.
pub fn valid_id(id: &str) -> bool {
    (1..=MAX_ID).contains(&id.len())
        && id
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
}

/// The name of mod `id`'s files in the asset index.
pub fn resource_of(id: &str) -> String {
    format!("{RESOURCE_PREFIX}{id}")
}

/// The mark of `rows`: another list, another order or another file gives another one. Empty for
/// none.
pub fn mark(rows: &[Row]) -> String {
    if rows.is_empty() {
        return String::new();
    }
    sha256(&serde_json::to_vec(rows).unwrap_or_default())
}

/// The page of `rows` that starts at `at`, and where the next one starts: at least one while there
/// is any, and no more than fit one answer.
pub fn page(rows: &[Row], at: usize) -> (&[Row], Option<usize>) {
    let rest = rows.get(at..).unwrap_or_default();
    let mut bytes = 0;
    let fits = |row: &&Row| {
        bytes += serde_json::to_string(row).map_or(PAGE_BYTES, |json| json.len()) + 1;
        bytes <= PAGE_BYTES
    };
    let fit = rest.iter().take_while(fits).count().max(1).min(rest.len());
    let next = at.saturating_add(fit);
    (&rest[..fit], (next < rows.len()).then_some(next))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str) -> Row {
        Row {
            id: id.into(),
            name: "Benches".into(),
            version: "1.0.0".into(),
            creator: "someone".into(),
            license: "MIT".into(),
            source: "github".into(),
            page: "https://github.com/someone/benches".into(),
            program: false,
            sha256: sha256(id.as_bytes()),
            blake3: "0".repeat(64),
            size: 1,
            deliver: Deliver::Server,
            url: String::new(),
            vicemods: None,
            second: None,
            entry: Vec::new(),
        }
    }

    #[test]
    fn pages_give_every_mod_once_and_the_mark_follows_the_list() {
        let rows: Vec<Row> = (0..MAX_MODS).map(|n| row(&format!("mod{n}"))).collect();
        let (mut at, mut seen) = (Some(0), Vec::new());
        while let Some(from) = at {
            let (part, next) = page(&rows, from);
            assert!(!part.is_empty());
            seen.extend(part.iter().cloned());
            at = next;
        }
        assert_eq!(seen, rows);
        assert_eq!(page(&rows, usize::MAX), (&[][..], None));
        assert_eq!(mark(&[]), "");
        assert_eq!(mark(&rows), mark(&rows.clone()));
        let mut other = rows.clone();
        other.swap(0, 1);
        assert_ne!(mark(&rows), mark(&other));
    }

    #[test]
    fn what_a_server_shows_is_plain_text() {
        assert_eq!(clean("  a\n\u{202e}b  c ", 64), "a b c");
        assert_eq!(clean("abcdef", 3), "abc");
        assert!(valid_id("vice-benches_2"));
        for bad in ["", "A", "a b", "a/b", "..", &"a".repeat(MAX_ID + 1)] {
            assert!(!valid_id(bad), "{bad}");
        }
    }
}
