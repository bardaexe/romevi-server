// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The rules for asset names and paths, the same on the server (when a resource starts) and in
//! every game (before a file reaches the disk or the game). A name the game is given is only
//! ever a checked leaf name; the server's paths and `as` names are never joined to a folder.

use super::kind::{Extension, extension_of};
use super::limits::{MAX_AS, MAX_ASSET_DEPTH, MAX_ASSET_NAME, MAX_ASSET_PATH};

/// The folder of a resource whose files are assets by themselves.
pub const STREAM_FOLDER: &str = "stream";

/// The extension whose names may also hold [`CLIP_DICTIONARY_MARK`]: the game names its
/// animation dictionaries with it (`your@dictionary`), and a streamed clip dictionary is
/// known by its file's name.
const CLIP_DICTIONARY_EXTENSION: &str = "zcd";

/// The character the game's animation dictionary names are made with, taken in a `.zcd` stem.
const CLIP_DICTIONARY_MARK: char = '@';

/// Names Windows keeps for devices, whatever their extension: never a file name.
const RESERVED: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// Why an asset's name, path or `as` is refused, in words for whoever wrote it.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NameProblem {
    #[error("`{0}` is longer than {MAX_ASSET_NAME} bytes")]
    NameTooLong(String),
    #[error("`{0}` must have exactly one dot, before its extension")]
    Dots(String),
    #[error("`{0}` has no name before its extension")]
    NoStem(String),
    #[error(
        "`{0}` contains `{1}`; asset names use ASCII letters, digits, `_`, `-` and one `.` only \
         (a clip dictionary, `.zcd`, may also use `@`)"
    )]
    Character(String, char),
    #[error("`{0}` is a name Windows keeps for a device; choose another")]
    Reserved(String),
    #[error(
        "`{0}` is not an asset file this place takes (code, scripts and unknown kinds never are)"
    )]
    Extension(String),
    #[error("`{0}` is longer than {MAX_ASSET_PATH} bytes")]
    PathTooLong(String),
    #[error("`{0}` goes more than {MAX_ASSET_DEPTH} folders deep")]
    TooDeep(String),
    #[error("`{0}` has a folder name that is empty, `.`, `..` or not plain ASCII")]
    Folder(String),
    #[error(
        "`{0}` is not a game name a data file can stand in for (ASCII, no `..`, no leading `/`, \
         at most {MAX_AS} bytes)"
    )]
    As(String),
}

/// Check an asset's leaf name (`garage_shelf.zdr`); its allowed extension.
pub fn check_leaf(name: &str) -> Result<&'static Extension, NameProblem> {
    if name.len() > MAX_ASSET_NAME {
        return Err(NameProblem::NameTooLong(name.to_owned()));
    }
    let clip_dictionary = is_clip_dictionary(name);
    if let Some(bad) = name.chars().find(|c| {
        !(c.is_ascii_alphanumeric()
            || matches!(c, '.' | '_' | '-')
            || (clip_dictionary && *c == CLIP_DICTIONARY_MARK))
    }) {
        return Err(NameProblem::Character(name.to_owned(), bad));
    }
    if name.matches('.').count() != 1 {
        return Err(NameProblem::Dots(name.to_owned()));
    }
    let (stem, _) = name.split_once('.').unwrap_or((name, ""));
    if stem.is_empty() {
        return Err(NameProblem::NoStem(name.to_owned()));
    }
    if RESERVED.contains(&stem.to_ascii_lowercase().as_str()) {
        return Err(NameProblem::Reserved(name.to_owned()));
    }
    extension_of(name).ok_or_else(|| NameProblem::Extension(name.to_owned()))
}

/// Whether `name` ends in the clip dictionary's extension (any case).
fn is_clip_dictionary(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case(CLIP_DICTIONARY_EXTENSION))
}

/// The lowercase name before the dot: what the game knows a file by.
pub fn stem(name: &str) -> String {
    name.split_once('.')
        .map_or(name, |(stem, _)| stem)
        .to_ascii_lowercase()
}

/// Check the path of a file in a resource's `stream/` folder (`stream/props/garage_shelf.zdr`),
/// as `/`-separated text from the resource's folder; the leaf's allowed extension.
pub fn check_stream_path(path: &str) -> Result<&'static Extension, NameProblem> {
    if path.len() > MAX_ASSET_PATH {
        return Err(NameProblem::PathTooLong(path.to_owned()));
    }
    let mut parts: Vec<&str> = path.split('/').collect();
    let leaf = parts.pop().unwrap_or_default();
    if parts.first() != Some(&STREAM_FOLDER) {
        return Err(NameProblem::Folder(path.to_owned()));
    }
    if parts.len() - 1 > MAX_ASSET_DEPTH {
        return Err(NameProblem::TooDeep(path.to_owned()));
    }
    if !parts.iter().all(|folder| plain_folder(folder)) {
        return Err(NameProblem::Folder(path.to_owned()));
    }
    let extension = check_leaf(leaf)?;
    if !extension.in_stream() {
        return Err(NameProblem::Extension(path.to_owned()));
    }
    Ok(extension)
}

/// Check the path of a data file a manifest lists (`data/shelf_tuning.zmt`): any folders of
/// the resource but `stream/`, the same rules for each part.
pub fn check_data_path(path: &str) -> Result<&'static Extension, NameProblem> {
    if path.len() > MAX_ASSET_PATH {
        return Err(NameProblem::PathTooLong(path.to_owned()));
    }
    let mut parts: Vec<&str> = path.split('/').collect();
    let leaf = parts.pop().unwrap_or_default();
    if parts.len() > MAX_ASSET_DEPTH || !parts.iter().all(|folder| plain_folder(folder)) {
        return Err(NameProblem::Folder(path.to_owned()));
    }
    let extension = check_leaf(leaf)?;
    if !extension.in_data_files() {
        return Err(NameProblem::Extension(path.to_owned()));
    }
    Ok(extension)
}

/// A folder name: ASCII letters, digits, `_` and `-`, not empty.
fn plain_folder(folder: &str) -> bool {
    !folder.is_empty()
        && folder
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
}

/// Check the game's name a data file stands in for: an archive path without its extension
/// (`zion2/handlinginfo`) or a mount path (`common:/data/dlclist.xml`). Lowercased, it is only
/// ever a key the game's names are compared with, never a path on anyone's disk.
pub fn check_as(name: &str) -> Result<String, NameProblem> {
    let refuse = || NameProblem::As(name.to_owned());
    if name.is_empty() || name.len() > MAX_AS || name.starts_with('/') {
        return Err(refuse());
    }
    let (prefix, rest) = match name.split_once(":/") {
        Some((prefix, rest)) => (Some(prefix), rest),
        None => (None, name),
    };
    if prefix.is_some_and(|prefix| prefix.is_empty() || !prefix.chars().all(is_name_char)) {
        return Err(refuse());
    }
    let parts_ok = rest.split('/').all(|part| {
        !part.is_empty()
            && part != "."
            && part != ".."
            && part
                .chars()
                .all(|c| is_name_char(c) || matches!(c, '.' | '-'))
    });
    if !parts_ok {
        return Err(refuse());
    }
    Ok(name.to_ascii_lowercase())
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}
