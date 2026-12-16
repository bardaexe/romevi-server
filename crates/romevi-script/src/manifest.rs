// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `manifest.lua`: a resource's scripts, files, dependencies and page, and words about it for
//! people. Eight keys (docs/design/SCRIPT-API.md, 6); any other is an error that names it and its
//! line.
use crate::sandbox::Sandbox; // B-g stub
use romevi_session::resource::{check_name, check_path, ui};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fmt,
    sync::{Arc, Mutex},
};
/// The file every resource has.
pub const FILE: &str = "manifest.lua";

#[derive(Clone, Debug, Default, Serialize, Deserialize)] pub struct Manifest { pub scripts: Vec<String>, pub files: Vec<String>, pub dependencies: Vec<String>, #[serde(default)] pub ui_page: Option<String>, #[serde(default)] pub ui_files: Vec<String>, #[serde(default)] pub ui_sites: Vec<String>, #[serde(default)] pub description: Option<String>, #[serde(default)] pub author: Option<String>, #[serde(default)] pub version: Option<String>, #[serde(default, skip)] pub notes: Vec<String> } // B-g §5.1 Manifest

/// Why a manifest cannot be used: the line, when known, and what is wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestError {
    pub line: Option<usize>,
    pub message: String,
}

impl ManifestError {
    fn new(line: Option<usize>, message: impl Into<String>) -> Self {
        Self {
            line,
            message: message.into(),
        }
    }
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "{FILE}:{line}: {}", self.message),
            None => write!(f, "{FILE}: {}", self.message),
        }
    }
}

impl std::error::Error for ManifestError {}

/// The lists a manifest fills, each with its singular form (`script 'a.lua'`).
const LISTS: [(&str, &str); 3] = [
    ("scripts", "script"),
    ("files", "file"),
    ("dependencies", "dependency"),
];

/// The keys that take a line of text for people.
const TEXTS: [&str; 3] = ["description", "author", "version"];

/// Every key a manifest has.
pub const KEYS: [&str; 12] = [
    "scripts",
    "script",
    "files",
    "file",
    "dependencies",
    "dependency",
    "ui_page",
    "ui_sites",
    "ui_site",
    "description",
    "author",
    "version",
];

/// What a key that is no more says instead of "unknown key".
fn gone(key: &str) -> Option<String> {
    Some(match key {
        "server_scripts" | "server_script" => {
            format!("'{key}' is now '{}'", key.replacen("server_", "", 1))
        }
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

#[derive(Default)]
struct Reading {
    lists: BTreeMap<&'static str, Vec<String>>,
    /// `description`, `author` and `version`.
    texts: BTreeMap<&'static str, String>,
    notes: Vec<String>,
    /// The first entry that cannot be used: the manifest stops there.
    failure: Option<ManifestError>,
    /// `ui_page`, and the line it is on.
    page: Option<(String, Option<usize>)>,
    /// Every `files` entry as written, for the page.
    ui_files: Vec<String>,
    /// `ui_sites`, checked, and the line of the first.
    sites: Vec<String>,
    sites_at: Option<usize>,
    /// The first `files` entry only a page may have (a pattern, an image...): refused at
    /// the end unless the manifest has `ui_page`.
    page_only: Option<ManifestError>,
}

/// The manifest line that called into Rust (level 1: the caller of this function).
fn line(lua: &mlua::Lua) -> Option<usize> {
    lua.inspect_stack(1, |debug| debug.current_line()).flatten()
}

fn note(line: Option<usize>, message: String) -> String {
    match line {
        Some(line) => format!("{FILE} line {line}: {message}"),
        None => format!("{FILE}: {message}"),
    }
}

/// The closest of `names` to a mistyped key, if one is near.
fn near<'a>(key: &str, names: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    names
        .into_iter()
        .map(|name| (distance(key, name), name))
        .filter(|(d, name)| *d <= 2.max(name.len() / 4))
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

/// What a Lua value is, in a sentence.
fn kind(value: &mlua::Value) -> &'static str {
    match value {
        mlua::Value::Nil => "nothing (nil)",
        mlua::Value::Boolean(_) => "a boolean",
        mlua::Value::Integer(_) | mlua::Value::Number(_) => "a number",
        mlua::Value::Table(_) => "a table",
        mlua::Value::Function(_) => "a function",
        _ => "a value of another kind",
    }
}

/// One entry of a list, checked: why it cannot be used, if it cannot.
fn check(list: &str, value: &str) -> Result<(), String> {
    if list == "dependencies" {
        return check_name(value).map_err(|why| format!("in `dependencies`, {why}"));
    }
    check_path(value).map_err(|why| format!("in `{list}`, {why}"))
}

/// A `files` entry as a page's file or pattern (`ui/**/*.png`): looser than a script's path.
fn check_page_file(value: &str) -> Result<(), String> {
    let plain = value.replace('*', "x");
    if value.contains("***") || plain.is_empty() {
        return Err(format!(
            "in `files`, `{value}` is not a pattern ROME VI reads"
        ));
    }
    ui::check_path(&plain).map_err(|why| format!("in `files`, {why}"))
}

/// A Lua error from running the manifest, as a line and a message.
fn located(error: &mlua::Error) -> ManifestError {
    let text = match error {
        mlua::Error::SyntaxError { message, .. } => message.clone(),
        mlua::Error::RuntimeError(message) => message.clone(),
        mlua::Error::CallbackError { cause, .. } => return located(cause),
        mlua::Error::MemoryError(_) => {
            return ManifestError::new(None, "the manifest uses too much memory");
        }
        other => other.to_string(),
    };
    if text.contains("resource instruction limit") || text.contains("cannot yield") {
        return ManifestError::new(
            None,
            "the manifest ran too long; it should only list files (a loop that never ends?)",
        );
    }
    // "manifest.lua:4: syntax error near 'is'"
    let prefix = format!("{FILE}:");
    if let Some(rest) = text.split_once(&prefix).map(|(_, rest)| rest)
        && let Some((number, message)) = rest.split_once(':')
        && let Ok(line) = number.trim().parse::<usize>()
    {
        let message = message.trim();
        let message = if matches!(error, mlua::Error::SyntaxError { .. }) {
            format!("this is not valid Lua: {message}")
        } else {
            message.to_owned()
        };
        return ManifestError::new(Some(line), message);
    }
    ManifestError::new(None, text)
} // B-g stub
impl Manifest { // B-g stub
    pub fn parse(bytes: &[u8]) -> Result<Self, ManifestError> {
        Self::read(bytes).map_err(|error| match error {
            Read::Manifest(error) => error,
            Read::Lua(error) => {
                ManifestError::new(None, format!("the manifest could not run: {error}"))
            }
        })
    }

    fn read(bytes: &[u8]) -> Result<Self, Read> { todo!("B-g §5.3 read") }
} // B-g stub

enum Read {
    Manifest(ManifestError),
    Lua(mlua::Error),
}

impl From<mlua::Error> for Read {
    fn from(error: mlua::Error) -> Self {
        Self::Lua(error)
    }
}

#[cfg(test)]
mod tests {
    use super::Manifest;

    #[test]
    fn scripts_files_and_dependencies_are_read_in_the_order_written() {
        let source = br#"
            description 'A HUD that shows your health'
            author 'Ana'
            version '1.0.0'
            scripts { 'config.lua', 'server.lua' }
            script 'db.lua'
            files { 'data/items.json' }
            dependency 'base'
            dependencies { 'bank' }
        "#;
        let manifest = Manifest::parse(source).unwrap();
        assert!(manifest.ui_page.is_none() && manifest.ui_files.is_empty());
        assert_eq!(manifest.scripts, ["config.lua", "server.lua", "db.lua"]);
        assert_eq!(manifest.files, ["data/items.json"]);
        assert_eq!(manifest.dependencies, ["base", "bank"]);
        assert_eq!(
            (
                manifest.description.as_deref(),
                manifest.author.as_deref(),
                manifest.version.as_deref()
            ),
            (
                Some("A HUD that shows your health"),
                Some("Ana"),
                Some("1.0.0")
            )
        );
        assert!(manifest.notes.is_empty(), "{:?}", manifest.notes);
    }

    #[test]
    fn every_other_key_is_an_error_that_names_it_and_its_line() {
        let error = |source: &str| Manifest::parse(source.as_bytes()).unwrap_err().to_string();
        assert_eq!(
            error("script 'a.lua'\ngame 'gta5'"),
            "manifest.lua:2: unknown key 'game'"
        );
        assert_eq!(
            error("fx_version 'cerulean'"),
            "manifest.lua:1: unknown key 'fx_version'"
        );
        assert_eq!(
            error("\nserver_scripts { 'a.lua' }"),
            "manifest.lua:2: 'server_scripts' is now 'scripts'"
        );
        assert_eq!(
            error("server_script 'a.lua'"),
            "manifest.lua:1: 'server_script' is now 'script'"
        );
        assert!(error("shared_script 'a.lua'").contains("list those scripts first in 'scripts'"));
        for key in ["client_scripts", "client_script", "legacy_client_scripts"] {
            let text = error(&format!("{key} 'a.lua'"));
            assert!(text.contains(&format!("'{key}' is gone")), "{text}");
        }
        assert_eq!(
            error("scirpt 'a.lua'"),
            "manifest.lua:1: unknown key 'scirpt' (did you mean 'script'?)"
        );
        assert!(error("version { '1' }").contains("`version` takes quoted text"));
    }

    #[test]
    fn a_page_reaches_the_sites_it_lists_and_only_https_ones() {
        let manifest = Manifest::parse(
            b"ui_page 'ui/index.html'\nfiles { 'ui/index.html' }\n\
              ui_sites { 'https://cdn.jsdelivr.net', 'https://Fonts.googleapis.com/' }\n\
              ui_site 'https://cdn.jsdelivr.net'",
        )
        .unwrap();
        assert_eq!(
            manifest.ui_sites,
            ["https://cdn.jsdelivr.net", "https://fonts.googleapis.com"]
        );
        let error = Manifest::parse(b"ui_page 'a.html'\nui_sites { 'http://example.com' }")
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("manifest.lua:2:") && error.contains("https only"),
            "{error}"
        );
        let error = Manifest::parse(b"ui_sites { 'https://127.0.0.1' }")
            .unwrap_err()
            .to_string();
        assert!(error.contains("digits"), "{error}");
        let manifest = Manifest::parse(b"ui_sites 'https://cdn.example.com'").unwrap();
        assert!(manifest.ui_sites.is_empty());
        assert!(
            manifest.notes[0].contains("without `ui_page`"),
            "{:?}",
            manifest.notes
        );
    }

    #[test]
    fn refusals_name_the_line_and_what_is_wrong() {
        let error = |source: &str| Manifest::parse(source.as_bytes()).unwrap_err().to_string();
        assert_eq!(
            error("description 'x'\nscript 'server.lua'\nfiles {\n 'html/index.html',\n}"),
            "manifest.lua:3: in `files`, `html/index.html` is not a .lua, .json or .txt file; \
             scripts and their data are only those. A page's files (HTML, CSS, JavaScript, \
             images, fonts) go in `files` of a resource with `ui_page`"
        );
        assert!(error("\n\nscript '@ox_lib/init.lua'").starts_with(
            "manifest.lua:3: in `scripts`, `@ox_lib/init.lua` names another resource's file"
        ));
        assert!(
            error("dependency 'PolyZone'")
                .contains("manifest.lua:1: in `dependencies`, `PolyZone` has capital letters")
        );
        assert_eq!(
            error("script 'server.lua'\nthis is not lua"),
            "manifest.lua:2: this is not valid Lua: syntax error near 'is'"
        );
        assert_eq!(
            error("scripts { 'a.lua', 42 }"),
            "manifest.lua:1: `scripts` entry 2 is a number, not a quoted name"
        );
        assert!(error("while true do end").contains("ran too long"));
        assert!(error("error('nope')").starts_with("manifest.lua:1: nope"));
    }

    #[test]
    fn a_page_takes_files_of_any_kind_and_patterns() {
        let manifest = Manifest::parse(
            b"files { 'ui/dist/**/*', 'ui/Logo Big.png', 'data/items.json' }\nui_page 'ui/dist/index.html'\nscript 'server.lua'",
        )
        .unwrap();
        assert_eq!(manifest.ui_page.as_deref(), Some("ui/dist/index.html"));
        assert_eq!(
            manifest.ui_files,
            ["ui/dist/**/*", "ui/Logo Big.png", "data/items.json"]
        );
        // Scripts' data stays what it was; the rest is only the page's.
        assert_eq!(manifest.files, ["data/items.json"]);
        let error = |source: &str| Manifest::parse(source.as_bytes()).unwrap_err().to_string();
        assert!(
            error("files { 'ui/**/*' }")
                .starts_with("manifest.lua:1: in `files`, `ui/**/*` uses wildcards")
        );
        assert!(error("ui_page 'https://example.com/'").contains("a page on the web"));
        assert!(
            error("ui_page 'a.html'\nui_page 'b.html'")
                .contains("manifest.lua:2: `ui_page` is set twice")
        );
        assert!(
            error("ui_page 'a.html'\nfiles { '../secret.html' }")
                .contains("manifest.lua:2: in `files`")
        );
        assert!(error("ui_page { 'a.html' }").contains("takes a quoted file name"));
    }

    /// Every `manifest.lua` under the folder `MANIFEST_CORPUS` names, read as the server
    /// reads it.
    /// `MANIFEST_CORPUS=<folder> cargo test -p romevi-script manifests_of -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a folder of resources"]
    fn manifests_of_a_folder_of_resources_are_read() {
        let root = std::env::var_os("MANIFEST_CORPUS").expect("MANIFEST_CORPUS");
        let mut folders = vec![std::path::PathBuf::from(root)];
        let (mut read, mut pages) = (0, 0);
        let mut refused = Vec::new();
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.file_name().is_some_and(|name| name == "manifest.lua") {
                    match Manifest::parse(&std::fs::read(&path).unwrap()) {
                        Ok(manifest) => {
                            read += 1;
                            pages += usize::from(manifest.ui_page.is_some());
                        }
                        Err(error) => refused.push(format!("{}: {error}", path.display())),
                    }
                }
            }
        }
        println!("{read} manifests read ({pages} with a page)");
        assert!(refused.is_empty(), "{refused:#?}");
    }
}
