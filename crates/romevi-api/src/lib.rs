// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! ROME VI's developer reference, generated from the code: the Lua API of server scripts and
//! in-game functions (its classes and groups, with their hooks), the console's commands,
//! the keys of server.toml (with its JSON Schema), the manifest's keys (with its own), the convars, the ACEs and the natives.
//!
//! What only a person can say (what a member is for, its parameters' meaning) is written in
//! `*.api.toml` files beside the code that registers it, and examples in `*.examples.toml`
//! files keyed by id; everything else is read from the code. The two are checked against each
//! other on every run: a class, member, command, setting or manifest key the code has
//! and no file describes, or one a file describes that the code no longer has, fails the run.
//!
//! `cargo run -p romevi-api` writes `docs/api`; `cargo run -p romevi-api -- --check` (and the
//! crate's test) fails when what is there is not what the code makes, or when an example breaks
//! the brief (`example_check/`). `-- --examples <file>...` checks those examples files alone, and
//! `-- --missing` lists the ids that have no example yet.
pub mod build;
pub mod classes;
pub mod config_schema;
pub mod docs;
#[doc(hidden)]
pub mod example_check;
pub mod facts;
pub mod luals;
pub mod manifest_schema;
pub mod model;
pub mod natives;
pub mod values;
// The examples' checks are in `example_check/`: a folder named `examples` is Cargo's.
pub use example_check as examples;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

/// The repository's root.
pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Where the output goes, from the root.
pub const OUTPUT: &str = "docs/api";

/// The JSON Schema of `romevi-api.json`.
pub const SCHEMA: &str = include_str!("romevi-api.schema.json");

/// Every file of `docs/api`, by its path there, as the code makes it now. The examples are
/// checked without starting them (`examples::check_all` starts them too).
pub fn generate(root: &Path) -> anyhow::Result<BTreeMap<String, String>> {
    // The server's code runs here (a probe resource, examples of server.toml): its log is not ours.
    romevi_server::log::silence();
    let reference = build::reference(root, None)?;
    examples::check(&reference, false, None)?.result()?;
    outputs(&reference.api)
}

/// The files of `docs/api` for `api`.
pub fn outputs(api: &model::Api) -> anyhow::Result<BTreeMap<String, String>> {
    let mut json = serde_json::to_string_pretty(api)?;
    json.push('\n');
    Ok(BTreeMap::from([
        ("romevi-api.json".to_owned(), json),
        (
            "romevi-api.schema.json".to_owned(),
            SCHEMA.replace("\r\n", "\n"),
        ),
        ("server.schema.json".to_owned(), config_schema::server(api)?),
        ("relay.schema.json".to_owned(), config_schema::relay()?),
        ("mods.schema.json".to_owned(), config_schema::mods()?),
        (
            "manifest.schema.json".to_owned(),
            manifest_schema::manifest(api)?,
        ),
        ("lua/server.lua".to_owned(), luals::side(api, "server")),
        ("lua/ingame.lua".to_owned(), luals::side(api, "ingame")),
        ("lua/natives.lua".to_owned(), luals::natives(api)),
        ("lua/pluto.lua".to_owned(), luals::pluto()?),
    ]))
}

/// The guide's page whose table of Pluto's additions is made here.
const PLUTO_PAGE: &str = "docs/site/developers/pluto.md";
/// Pluto's words and symbols, for the editor.
const PLUTO_TOKENS: &str = "tools/vscode/data/pluto-tokens.json";

/// The files outside `docs/api` that the code makes, by their path from the root.
fn elsewhere(root: &Path) -> anyhow::Result<Vec<(&'static str, String)>> {
    let page = std::fs::read_to_string(root.join(PLUTO_PAGE))?;
    Ok(vec![
        (PLUTO_PAGE, luals::with_table(&page)?),
        (PLUTO_TOKENS, luals::tokens()),
    ])
}

/// Write `files` into `docs/api`, and remove what the generator no longer makes.
pub fn write(root: &Path, files: &BTreeMap<String, String>) -> anyhow::Result<()> {
    let output = root.join(OUTPUT);
    for stale in stale(root, files)? {
        std::fs::remove_file(output.join(stale))?;
    }
    for (path, text) in files {
        let path = output.join(path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, text)?;
    }
    for (path, text) in elsewhere(root)? {
        std::fs::write(root.join(path), text)?;
    }
    Ok(())
}

/// Files in `docs/api` the generator does not make.
fn stale(root: &Path, files: &BTreeMap<String, String>) -> anyhow::Result<Vec<String>> {
    let output = root.join(OUTPUT);
    if !output.exists() {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    docs::find(&output, "", &mut found)?;
    Ok(found
        .iter()
        .map(|path| docs::relative(&output, path))
        .filter(|path| !files.contains_key(path))
        .collect())
}

/// What differs between `docs/api` and `files`: each file that is missing, changed or extra.
pub fn differences(root: &Path, files: &BTreeMap<String, String>) -> anyhow::Result<Vec<String>> {
    let output = root.join(OUTPUT);
    let mut differences = Vec::new();
    for (path, text) in files {
        // Git may check text out with CRLF line ends.
        match std::fs::read_to_string(output.join(path)) {
            Ok(there) if there.replace("\r\n", "\n") == *text => {}
            Ok(_) => differences.push(format!("{OUTPUT}/{path} is out of date")),
            Err(_) => differences.push(format!("{OUTPUT}/{path} is missing")),
        }
    }
    for (path, text) in elsewhere(root)? {
        match std::fs::read_to_string(root.join(path)) {
            Ok(there) if there.replace("\r\n", "\n") == text => {}
            _ => differences.push(format!("{path} is out of date")),
        }
    }
    for path in stale(root, files)? {
        differences.push(format!("{OUTPUT}/{path} is not made by the generator"));
    }
    Ok(differences)
}
