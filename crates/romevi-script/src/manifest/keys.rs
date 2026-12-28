// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The keys a manifest has and what each takes, the ones that are gone, the closest one to a
//! mistyped key, and what an entry of each list may be.

use romevi_session::nui;
use romevi_session::resource::{check_name, check_path};

/// What a key takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takes {
    /// A list of names in quotes.
    List(List),
    /// One line of text for people.
    Text,
    /// The path of one HTML file.
    Page,
    /// `true` or `false`.
    Switch,
    /// A table: each permission's name with its reason.
    Permissions,
    /// A table for each file: `file` and `as`.
    DataFiles,
}

/// The keys that take a list of names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Scripts,
    Files,
    Dependencies,
    NeedsMods,
    DuiPages,
    GfxMovies,
    UiSites,
    Replace,
    Maps,
}

impl List {
    /// The key, as a manifest has it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Scripts => "scripts",
            Self::Files => "files",
            Self::Dependencies => "dependencies",
            Self::NeedsMods => "needs_mods",
            Self::DuiPages => "dui_pages",
            Self::GfxMovies => "gfx_movies",
            Self::UiSites => "ui_sites",
            Self::Replace => "replace",
            Self::Maps => "maps",
        }
    }

    /// An entry, to show how the list is written.
    pub(super) fn sample(self) -> &'static str {
        match self {
            Self::Scripts => "server.lua",
            Self::Files => "data/items.json",
            Self::Dependencies => "bank",
            Self::NeedsMods => "benches",
            Self::DuiPages => "ui/screen.html",
            Self::GfxMovies => "hud/speed.gfx",
            Self::UiSites => "https://cdn.example.com",
            Self::Replace => "garage_sign.ztd",
            Self::Maps => "maps/garage.lua",
        }
    }
}

/// How many keys a manifest has.
const COUNT: usize = 16;

/// Every key a manifest has, with what it takes.
pub const TAKES: [(&str, Takes); COUNT] = [
    ("description", Takes::Text),
    ("author", Takes::Text),
    ("version", Takes::Text),
    ("scripts", Takes::List(List::Scripts)),
    ("files", Takes::List(List::Files)),
    ("dependencies", Takes::List(List::Dependencies)),
    ("needs_mods", Takes::List(List::NeedsMods)),
    ("ui_page", Takes::Page),
    ("dui_pages", Takes::List(List::DuiPages)),
    ("gfx_movies", Takes::List(List::GfxMovies)),
    ("ui_sites", Takes::List(List::UiSites)),
    ("permissions", Takes::Permissions),
    ("replace", Takes::List(List::Replace)),
    ("data_files", Takes::DataFiles),
    ("maps", Takes::List(List::Maps)),
    ("compatible_mode", Takes::Switch),
];

/// The names of [`TAKES`].
pub const KEYS: [&str; COUNT] = {
    let mut names = [""; COUNT];
    let mut at = 0;
    while at < COUNT {
        names[at] = TAKES[at].0;
        at += 1;
    }
    names
};

/// What the key `name` takes, when a manifest has it.
pub(super) fn takes(name: &str) -> Option<Takes> {
    let found = TAKES.iter().find(|(key, _)| *key == name);
    found.map(|(_, takes)| *takes)
}

/// What is said of `key`, which a manifest does not have; `names` are those it may have meant.
pub(super) fn unknown(key: &str, names: &[&str]) -> String {
    gone(key).unwrap_or_else(|| match near(key, names.iter().copied()) {
        Some(close) => format!("unknown key '{key}' (did you mean '{close}'?)"),
        None => format!("unknown key '{key}'"),
    })
}

/// What a key that is no more says instead of "unknown key".
fn gone(key: &str) -> Option<String> {
    Some(match key {
        "server_scripts" | "server_script" => format!("'{key}' is now 'scripts'"),
        "shared_scripts" | "shared_script" => {
            format!("'{key}' is gone: list those scripts first in 'scripts'")
        }
        "client_scripts" | "client_script" | "legacy_client_scripts" => format!(
            "'{key}' is gone: a resource's scripts run on the server, and what runs in players' \
             games is an in-game function"
        ),
        _ => return None,
    })
}

/// The edits a key may be off by and still be suggested, however short.
const MIN_NEAR_EDITS: usize = 2;
/// A longer key may be off by one edit for every this many characters.
const CHARS_PER_EDIT: usize = 4;

/// The closest of `names` to a mistyped key, if one is near.
pub(super) fn near<'a>(key: &str, names: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    names
        .into_iter()
        .map(|name| (distance(key, name), name))
        .filter(|(edits, name)| *edits <= MIN_NEAR_EDITS.max(name.len() / CHARS_PER_EDIT))
        .min()
        .map(|(_, name)| name)
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let next = (row[j + 1] + 1)
                .min(row[j] + 1)
                .min(previous + usize::from(ca != *cb));
            previous = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

/// Whether `value` may be an entry of `list`, for the lists without a rule of their own in
/// `reading`: why not, if not.
pub(super) fn check(list: List, value: &str) -> Result<(), String> {
    let name = list.name();
    match list {
        List::Dependencies | List::NeedsMods => {
            check_name(value).map_err(|why| format!("in `{name}`, {why}"))
        }
        List::Replace => super::streamed::check_replace(value),
        List::Maps => super::streamed::check_map(value),
        _ => check_path(value).map_err(|why| format!("in `{name}`, {why}")),
    }
}

/// A `files` entry as a page's file or pattern (`ui/**/*.png`): looser than a script's path.
pub(super) fn check_page_file(value: &str) -> Result<(), String> {
    let plain = value.replace('*', "x");
    if value.contains("***") || plain.is_empty() {
        return Err(format!(
            "in `files`, `{value}` is not a pattern ROME VI reads"
        ));
    }
    nui::check_path(&plain).map_err(|why| format!("in `files`, {why}"))
}
