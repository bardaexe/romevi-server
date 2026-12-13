//! ROME VI's developer reference, generated from the code: the Lua API of server scripts,
//! in-game functions and legacy client scripts, the events, the console's commands and
//! server.cfg's lines, the settings, the manifest's keys, the convars, the ACEs and the natives.
//!
//! What only a person can say (what a function is for, its parameters' meaning) is written in
//! `*.api.toml` files beside the code that registers it, and examples in `*.examples.toml`
//! files keyed by id; everything else is read from the code. The two are checked against each
//! other on every run: a function, event, command, setting or manifest key the code has and no
//! file describes, or one a file describes that the code no longer has, fails the run.
//!
//! `cargo run -p romevi-api` writes `docs/api`; `cargo run -p romevi-api -- --check` (and the
//! crate's test) fails when what is there is not what the code makes.
pub mod build;
pub mod classes;
pub mod docs;
pub mod facts;
pub mod luals;
pub mod model;
pub mod natives;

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

/// Every file of `docs/api`, by its path there, as the code makes it now.
pub fn generate(root: &Path) -> anyhow::Result<BTreeMap<String, String>> {
    // The server's code runs here (a probe resource, server.cfg lines): its log is not ours.
    romevi_server::log::silence();
    let api = build::build(root)?;
    let mut json = serde_json::to_string_pretty(&api)?;
    json.push('\n');
    Ok(BTreeMap::from([
        ("romevi-api.json".to_owned(), json),
        (
            "romevi-api.schema.json".to_owned(),
            SCHEMA.replace("\r\n", "\n"),
        ),
        ("lua/server.lua".to_owned(), luals::side(&api, "server")),
        ("lua/ingame.lua".to_owned(), luals::side(&api, "ingame")),
        ("lua/legacy.lua".to_owned(), luals::side(&api, "legacy")),
        ("lua/natives.lua".to_owned(), luals::natives(&api)),
    ]))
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
    for path in stale(root, files)? {
        differences.push(format!("{OUTPUT}/{path} is not made by the generator"));
    }
    Ok(differences)
}
